// TunReader.kt – Dedicated TUN file descriptor reader thread.
//
// Reads raw IP packets from the TUN interface and feeds them into
// the NetStack for protocol processing and tunnel forwarding.
//
// P0: simple blocking read loop on a background thread.
// P1: zero-copy reads, batched dispatch, back-pressure.

package com.fancy2110.tunnel

import android.os.ParcelFileDescriptor
import java.io.FileInputStream
import java.util.concurrent.atomic.AtomicBoolean

class TunReader(
    private val descriptor: ParcelFileDescriptor,
    private val netStack: NetStack,
) {
    @Volatile
    var running = AtomicBoolean(false)
        private set

    private var thread: Thread? = null

    fun start() {
        if (running.getAndSet(true)) return
        thread = Thread(
            { readLoop() },
            "qianlier-tun-reader",
        ).also { it.isDaemon = true; it.start() }
    }

    fun stop() {
        running.set(false)
        thread?.interrupt()
        thread = null
    }

    private fun readLoop() {
        val input = FileInputStream(descriptor.fileDescriptor)
        val packet = ByteArray(65_535) // MTU max
        try {
            while (running.get()) {
                val length = input.read(packet)
                if (length <= 0) continue
                TunnelState.packets.incrementAndGet()
                TunnelState.bytes.addAndGet(length.toLong())
                netStack.processPacket(packet, length)
            }
        } catch (e: Exception) {
            if (running.get()) {
                TunnelState.state = "failed"
                TunnelState.error = e.message ?: e.javaClass.simpleName
            }
        } finally {
            running.set(false)
        }
    }
}
