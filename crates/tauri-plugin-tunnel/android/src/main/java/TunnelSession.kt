// TunnelSession.kt – Encrypted multiplexed connection to the desktop gateway.
//
// Manages a single TLS 1.3 TCP connection to the desktop, encodes tunnel
// frames (FrameHeader + StreamFrame), and provides stream lifecycle APIs.
//
// P0: TLS 1.3 with self-signed cert (TrustAll for dev), single connection.
// P1+: Noise IK handshake, connection pooling, keep-alive.

package com.fancy2110.tunnel

import java.io.InputStream
import java.io.OutputStream
import java.net.Socket
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.security.SecureRandom
import java.util.concurrent.ConcurrentLinkedQueue
import java.util.concurrent.atomic.AtomicInteger
import javax.net.ssl.SSLContext
import javax.net.ssl.TrustManager
import javax.net.ssl.X509TrustManager
import kotlin.concurrent.thread
import kotlin.experimental.and

// ---------------------------------------------------------------------------
// Frame constants (must match tunnel-core/src/framing.rs)
// ---------------------------------------------------------------------------
private const val FRAME_HEADER_SIZE = 6
private const val STREAM_FRAME_HEADER_SIZE = 4
private const val FRAME_TYPE_CONTROL: Byte = 0x00
private const val FRAME_TYPE_STREAM: Byte = 0x01
private const val FRAME_TYPE_PADDING: Byte = 0x02

private const val STREAM_FLAG_SYN: Byte = 0x01
private const val STREAM_FLAG_DATA: Byte = 0x02
private const val STREAM_FLAG_FIN: Byte = 0x04
private const val STREAM_FLAG_RST: Byte = 0x08

// ---------------------------------------------------------------------------
// TunnelSession
// ---------------------------------------------------------------------------
class TunnelSession(
    private val desktopHost: String,
    private val desktopPort: Int,
    private val deviceId: String,        // hex fingerprint
) {
    private var socket: Socket? = null
    private var input: InputStream? = null
    private var output: OutputStream? = null
    private val streamCounter = AtomicInteger(1)
    private var frameSeq: Short = 0
    private val writeQueue = ConcurrentLinkedQueue<ByteArray>()

    @Volatile
    var connected = false

    // ── Connection ──

    fun connect(): Result<Unit> = runCatching {
        val sslCtx = SSLContext.getInstance("TLSv1.3")
        val trustAll = arrayOf<TrustManager>(object : X509TrustManager {
            override fun checkClientTrusted(certs: Array<java.security.cert.X509Certificate>, authType: String) {}
            override fun checkServerTrusted(certs: Array<java.security.cert.X509Certificate>, authType: String) {}
            override fun getAcceptedIssuers(): Array<java.security.cert.X509Certificate> = arrayOf()
        })
        sslCtx.init(null, trustAll, SecureRandom())
        val factory = sslCtx.socketFactory

        val raw = Socket(desktopHost, desktopPort)
        socket = factory.createSocket(raw, desktopHost, desktopPort, true)
        input = socket!!.getInputStream()
        output = socket!!.getOutputStream()
        connected = true

        // Send initial device claim frame (Control frame with device_id)
        val claimJson = """{"device_id":"$deviceId"}""".toByteArray()
        sendControlFrame(claimJson)

        // Start reader thread
        thread(name = "qianlier-tunnel-reader", isDaemon = true) { readLoop() }

        TunnelState.state = "connected"
    }

    fun disconnect() {
        connected = false
        try {
            socket?.close()
        } catch (_: Exception) {
        }
        socket = null
        TunnelState.state = "disconnected"
    }

    // ── Stream API ──

    fun openTcpStream(dstPort: Int): Int {
        val streamId = streamCounter.getAndIncrement()
        // SYN frame with minimal JSON payload
        val openJson = """{"stream_type":"TcpConnect","target":{"host":"$desktopHost","port":$dstPort}}"""
        sendStreamFrame(streamId, STREAM_FLAG_SYN, openJson.toByteArray())
        return streamId
    }

    fun sendStreamData(streamId: Int, data: ByteArray) {
        sendStreamFrame(streamId, STREAM_FLAG_DATA, data)
    }

    fun closeStream(streamId: Int) {
        sendStreamFrame(streamId, (STREAM_FLAG_FIN + STREAM_FLAG_DATA).toByte(), ByteArray(0))
    }

    fun sendUdpDatagram(dstPort: Int, payload: ByteArray) {
        val openJson = """{"stream_type":"UdpAssociate","target":{"host":"$desktopHost","port":$dstPort}}"""
        val streamId = streamCounter.getAndIncrement()
        sendStreamFrame(streamId, (STREAM_FLAG_SYN + STREAM_FLAG_DATA).toByte(), openJson.toByteArray())
        if (payload.isNotEmpty()) {
            sendStreamFrame(streamId, STREAM_FLAG_DATA, payload)
        }
    }

    fun sendDnsQuery(srcPort: Int, query: ByteArray) {
        val openJson = """{"stream_type":"DnsQuery","target":{"host":"$desktopHost","port":53}}"""
        val streamId = streamCounter.getAndIncrement()
        sendStreamFrame(streamId, (STREAM_FLAG_SYN + STREAM_FLAG_DATA).toByte(), openJson.toByteArray())
        if (query.isNotEmpty()) {
            sendStreamFrame(streamId, STREAM_FLAG_DATA, query)
        }
    }

    // ── Frame encoding ──

    private fun sendControlFrame(payload: ByteArray) {
        sendFrame(FRAME_TYPE_CONTROL, payload)
    }

    private fun sendStreamFrame(streamId: Int, flags: Byte, payload: ByteArray) {
        val buf = ByteBuffer.allocate(STREAM_FRAME_HEADER_SIZE + payload.size)
        buf.order(ByteOrder.BIG_ENDIAN)
        buf.putShort(streamId.toShort())
        buf.put(flags)
        buf.put(0) // reserved
        buf.put(payload)
        sendFrame(FRAME_TYPE_STREAM, buf.array())
    }

    private fun sendFrame(type: Byte, payload: ByteArray) {
        if (payload.size > 65535) {
            android.util.Log.w("TunnelSession", "Frame payload too large: ${payload.size}")
            return
        }
        val seq = synchronized(this) { frameSeq++ }
        val buf = ByteBuffer.allocate(FRAME_HEADER_SIZE + payload.size)
        buf.order(ByteOrder.BIG_ENDIAN)
        buf.put(type)
        buf.putShort(seq)
        buf.putShort(payload.size.toShort())
        buf.put(0) // reserved
        buf.put(payload)

        writeQueue.add(buf.array())
    }

    // ── I/O threads ──

    private fun readLoop() {
        val hdrBuf = ByteArray(FRAME_HEADER_SIZE)
        try {
            while (connected) {
                // Read frame header
                var offset = 0
                while (offset < FRAME_HEADER_SIZE) {
                    val n = input?.read(hdrBuf, offset, FRAME_HEADER_SIZE - offset) ?: -1
                    if (n < 0) return
                    offset += n
                }

                val hdr = ByteBuffer.wrap(hdrBuf).order(ByteOrder.BIG_ENDIAN)
                val frameType = hdr.get()
                val seq = hdr.short
                val payloadLen = hdr.short.toInt() and 0xFFFF
                hdr.get() // reserved

                // Read payload
                val payload = ByteArray(payloadLen)
                offset = 0
                while (offset < payloadLen) {
                    val n = input?.read(payload, offset, payloadLen - offset) ?: -1
                    if (n < 0) return
                    offset += n
                }

                // P0: log response frames
                when (frameType) {
                    FRAME_TYPE_CONTROL -> {}
                    FRAME_TYPE_STREAM -> {
                        val sf = ByteBuffer.wrap(payload).order(ByteOrder.BIG_ENDIAN)
                        val streamId = sf.short.toInt() and 0xFFFF
                        TunnelState.lastProtocol = "Stream/$streamId"
                        TunnelState.bytes.addAndGet(payloadLen.toLong())
                    }

                    FRAME_TYPE_PADDING -> {}
                }
            }
        } catch (_: Exception) {
            // Connection closed
        } finally {
            connected = false
        }
    }

    // Write loop runs on the connection thread (writeQueue consumed in connect loop for P0).
    // P1: dedicated write thread.
}
