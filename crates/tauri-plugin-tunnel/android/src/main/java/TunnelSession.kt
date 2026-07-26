// TunnelSession.kt – Encrypted multiplexed connection to the desktop gateway.
//
// P1: Auto-reconnect with exponential backoff, keep-alive, write thread.

package com.fancy2110.tunnel

import java.io.InputStream
import java.io.OutputStream
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.NetworkInterface
import java.net.Socket
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.security.SecureRandom
import java.util.concurrent.ConcurrentLinkedQueue
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicLong
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLSocket
import javax.net.ssl.TrustManager
import javax.net.ssl.X509TrustManager
import kotlin.concurrent.thread
import kotlin.experimental.and
import kotlin.math.min
import kotlin.math.pow

// ── Frame constants (must match tunnel-core/src/framing.rs) ──
private const val FRAME_HEADER_SIZE = 6
private const val STREAM_FRAME_HEADER_SIZE = 4
private const val FRAME_TYPE_CONTROL: Byte = 0x00
private const val FRAME_TYPE_STREAM: Byte = 0x01
private const val FRAME_TYPE_PADDING: Byte = 0x02

private const val STREAM_FLAG_SYN: Byte = 0x01
private const val STREAM_FLAG_DATA: Byte = 0x02
private const val STREAM_FLAG_FIN: Byte = 0x04
private const val STREAM_FLAG_RST: Byte = 0x08

// ── Reconnection constants ──
private const val MAX_RETRIES = 10
private const val BASE_RETRY_MS = 1000L   // 1 second
private const val MAX_RETRY_MS = 60000L   // 1 minute
private const val KEEPALIVE_INTERVAL_MS = 15000L // 15 seconds

// ── Session state ──
enum class SessionState {
    DISCONNECTED, CONNECTING, CONNECTED, RECONNECTING
}

// ── TunnelSession ──
class TunnelSession(
    private val desktopHost: String,
    private val desktopPort: Int,
    private val deviceId: String,
    private val allowInsecureDebugTls: Boolean,
    private val protectSocket: (Socket) -> Boolean,
) {
    private var socket: Socket? = null
    private var input: InputStream? = null
    private var output: OutputStream? = null
    private val streamCounter = AtomicInteger(1)
    private var frameSeq: Short = 0
    private val writeQueue = ConcurrentLinkedQueue<ByteArray>()
    private val retryCount = AtomicLong(0)
    private var readerThread: Thread? = null
    private var writerThread: Thread? = null

    @Volatile
    var connected = false
    @Volatile
    var state = SessionState.DISCONNECTED

    companion object {
        private const val TAG = "TunnelSession"
        private var bytesReceived = AtomicLong(0)
    }

    // ── Connection with retry ──
    fun connect(): Result<Unit> = runCatching { doConnect() }

    private fun connectWithRetry() {
        state = SessionState.CONNECTING
        var lastError: Exception? = null

        for (attempt in 0 until MAX_RETRIES) {
            if (!connected) {
                try {
                    doConnect()
                    state = SessionState.CONNECTED
                    retryCount.set(0)
                    return
                } catch (e: Exception) {
                    lastError = e
                    state = SessionState.RECONNECTING
                    android.util.Log.i(TAG, "reconnect: attempt ${attempt + 1}/$MAX_RETRIES to $desktopHost:$desktopPort")
                    android.util.Log.w(TAG, "Desktop connection attempt ${attempt + 1} failed", e)
                    val delay = calculateBackoff(attempt)
                    Thread.sleep(delay)
                }
            }
        }

        // If we get here, all retries failed
        state = SessionState.DISCONNECTED
        android.util.Log.e(TAG, "reconnect: all $MAX_RETRIES attempts exhausted")
        throw lastError ?: Exception("Failed to connect after $MAX_RETRIES attempts")
    }

    private fun doConnect() {
        check(allowInsecureDebugTls) {
            "A paired desktop certificate is required outside debug builds"
        }
        val sslCtx = SSLContext.getInstance("TLSv1.3")
        val trustAll = arrayOf<TrustManager>(object : X509TrustManager {
            override fun checkClientTrusted(certs: Array<out java.security.cert.X509Certificate>?, authType: String?) {}
            override fun checkServerTrusted(certs: Array<out java.security.cert.X509Certificate>?, authType: String?) {}
            override fun getAcceptedIssuers(): Array<java.security.cert.X509Certificate> = arrayOf()
        })
        sslCtx.init(null, trustAll, SecureRandom())
        val factory = sslCtx.socketFactory

        val raw = Socket()
        if (isLocalDesktopGateway()) {
            android.util.Log.d(TAG, "conn: skipping VPN protection for local gateway $desktopHost")
        } else {
            check(protectSocket(raw)) { "Failed to protect the desktop tunnel socket" }
        }
        raw.connect(InetSocketAddress(desktopHost, desktopPort), 5000)
        android.util.Log.d(TAG, "conn: tcp connected to $desktopHost:$desktopPort")
        val tlsSocket = factory.createSocket(raw, desktopHost, desktopPort, true) as SSLSocket
        tlsSocket.soTimeout = 5000
        tlsSocket.startHandshake()
        android.util.Log.d(TAG, "conn: tls handshake complete")
        socket = tlsSocket
        input = tlsSocket.getInputStream()
        output = tlsSocket.getOutputStream()
        connected = true

        // Send initial device claim frame
        val claimJson = """{"device_id":"$deviceId"}""".toByteArray()
        sendControlFrame(claimJson)
        android.util.Log.d(TAG, "conn: device claim sent for $deviceId")

        // Start reader and writer threads
        readerThread = thread(name = "qianlier-tunnel-reader", isDaemon = true) { readLoop() }
        writerThread = thread(name = "qianlier-tunnel-writer", isDaemon = true) { writeLoop() }

        TunnelState.state = "connected"
    }

    private fun isLocalDesktopGateway(): Boolean {
        val address = runCatching { InetAddress.getByName(desktopHost) }.getOrNull() ?: return false
        return address.isLoopbackAddress ||
            isEmulatorHostAlias(address) ||
            isOnLocalSubnet(address)
    }

    private fun isEmulatorHostAlias(address: InetAddress): Boolean {
        val hostAddress = address.hostAddress ?: return false
        return hostAddress == "10.0.2.2" || hostAddress == "10.0.3.2"
    }

    private fun isOnLocalSubnet(remote: InetAddress): Boolean =
        runCatching {
            val interfaces = NetworkInterface.getNetworkInterfaces() ?: return false
            while (interfaces.hasMoreElements()) {
                val networkInterface = interfaces.nextElement()
                if (!networkInterface.isUp || networkInterface.isLoopback) continue
                for (local in networkInterface.interfaceAddresses) {
                    val localAddress = local.address ?: continue
                    val prefixLength = local.networkPrefixLength.toInt()
                    if (
                        prefixLength <= 0 ||
                        localAddress.address.size != remote.address.size
                    ) {
                        continue
                    }
                    if (hasSamePrefix(localAddress.address, remote.address, prefixLength)) {
                        android.util.Log.d(
                            TAG,
                            "conn: gateway $desktopHost shares ${networkInterface.name}/$prefixLength",
                        )
                        return true
                    }
                }
            }
            false
        }.getOrDefault(false)

    private fun hasSamePrefix(left: ByteArray, right: ByteArray, prefixLength: Int): Boolean {
        val fullBytes = prefixLength / 8
        val remainingBits = prefixLength % 8
        for (index in 0 until fullBytes) {
            if (left[index] != right[index]) return false
        }
        if (remainingBits == 0) return true
        val mask = (0xff shl (8 - remainingBits)).toByte()
        return (left[fullBytes] and mask) == (right[fullBytes] and mask)
    }

    fun disconnect() {
        android.util.Log.i(TAG, "conn: disconnected ($bytesReceived bytes received)")
        connected = false
        state = SessionState.DISCONNECTED
        try { socket?.close() } catch (_: Exception) {}
        socket = null; input = null; output = null
        readerThread?.interrupt(); readerThread = null
        writerThread?.interrupt(); writerThread = null
        TunnelState.state = "disconnected"
    }

    // ── Exponential backoff ──
    private fun calculateBackoff(attempt: Int): Long {
        val delay = BASE_RETRY_MS * 2.0.pow(attempt.toDouble()).toLong()
        return min(delay, MAX_RETRY_MS)
    }

    // ── Keep-alive ──
    private fun sendPing() {
        val payload = """{"type":"ping"}""".toByteArray()
        sendControlFrame(payload)
    }

    // ── Stream API ──
    fun openTcpStream(destinationHost: String, dstPort: Int): Int {
        val streamId = streamCounter.getAndIncrement()
        val openJson = """{"stream_type":"TcpConnect","target":{"host":"$destinationHost","port":$dstPort}}"""
        sendStreamFrame(streamId, STREAM_FLAG_SYN, openJson.toByteArray())
        return streamId
    }

    fun sendStreamData(streamId: Int, data: ByteArray) {
        sendStreamFrame(streamId, STREAM_FLAG_DATA, data)
    }

    fun closeStream(streamId: Int) {
        sendStreamFrame(streamId, (STREAM_FLAG_FIN + STREAM_FLAG_DATA).toByte(), ByteArray(0))
    }

    fun sendUdpDatagram(destinationHost: String, dstPort: Int, payload: ByteArray) {
        val openJson = """{"stream_type":"UdpAssociate","target":{"host":"$destinationHost","port":$dstPort}}"""
        val streamId = streamCounter.getAndIncrement()
        sendStreamFrame(streamId, (STREAM_FLAG_SYN + STREAM_FLAG_DATA).toByte(), openJson.toByteArray())
        if (payload.isNotEmpty()) {
            sendStreamFrame(streamId, STREAM_FLAG_DATA, payload)
        }
    }

    fun sendDnsQuery(_srcPort: Int, query: ByteArray) {
        val openJson = """{"stream_type":"DnsQuery","target":{"host":"$desktopHost","port":53}}"""
        val streamId = streamCounter.getAndIncrement()
        sendStreamFrame(streamId, (STREAM_FLAG_SYN + STREAM_FLAG_DATA).toByte(), openJson.toByteArray())
        if (query.isNotEmpty()) {
            sendStreamFrame(streamId, STREAM_FLAG_DATA, query)
        }
    }

    // ── Frame encoding ──
    private fun sendControlFrame(payload: ByteArray) { sendFrame(FRAME_TYPE_CONTROL, payload) }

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

    // ── Write loop (dedicated thread) ──
    private fun writeLoop() {
        var lastPing = System.currentTimeMillis()
        try {
            while (connected) {
                // Drain write queue
                var frame = writeQueue.poll()
                if (frame != null) {
                    output?.write(frame)
                    output?.flush()
                    continue
                }

                // Send keep-alive ping periodically
                val now = System.currentTimeMillis()
                if (now - lastPing >= KEEPALIVE_INTERVAL_MS) {
                    sendPing()
                    lastPing = now
                }

                Thread.sleep(50) // yield
            }
        } catch (_: Exception) {
            // Connection lost
        }
    }

    // ── Read loop ──
    private fun readLoop() {
        val hdrBuf = ByteArray(FRAME_HEADER_SIZE)
        try {
            while (connected) {
                var offset = 0
                while (offset < FRAME_HEADER_SIZE) {
                    val n = input?.read(hdrBuf, offset, FRAME_HEADER_SIZE - offset) ?: -1
                    if (n < 0) return
                    offset += n
                }

                val hdr = ByteBuffer.wrap(hdrBuf).order(ByteOrder.BIG_ENDIAN)
                val frameType = hdr.get()
                hdr.short // sequence
                val payloadLen = hdr.short.toInt() and 0xFFFF
                hdr.get() // reserved

                val payload = ByteArray(payloadLen)
                offset = 0
                while (offset < payloadLen) {
                    val n = input?.read(payload, offset, payloadLen - offset) ?: -1
                    if (n < 0) return
                    offset += n
                }

                when (frameType) {
                    FRAME_TYPE_CONTROL -> {
                        // Handle control frames (ping/pong)
                        val json = String(payload)
                        if (json.contains("\"pong\"")) {
                            // Received pong — connection is healthy
                        }
                    }
                    FRAME_TYPE_STREAM -> {
                        val sf = ByteBuffer.wrap(payload).order(ByteOrder.BIG_ENDIAN)
                        val streamId = sf.short.toInt() and 0xFFFF
                        TunnelState.lastProtocol = "Stream/$streamId"
                        TunnelState.bytes.addAndGet(payloadLen.toLong())
                        bytesReceived.addAndGet(payloadLen.toLong())
                    }
                    FRAME_TYPE_PADDING -> {}
                }
            }
        } catch (_: Exception) {
            // Connection closed
        } finally {
            connected = false
            // Set disconnected state so VPN service knows the tunnel is down.
            // Auto-reconnect is handled by the VPN service restarting the full
            // pipeline (TUN → NetStack → TunnelSession), not by creating a new
            // TunnelSession that the VPN service doesn't know about.
            state = SessionState.DISCONNECTED
            android.util.Log.i(TAG, "conn: reader loop ended, bytes received: ${bytesReceived.get()}")
        }
    }
}
