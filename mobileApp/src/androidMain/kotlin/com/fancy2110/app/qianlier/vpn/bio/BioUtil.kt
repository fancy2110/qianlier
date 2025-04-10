package com.fancy2110.app.qianlier.vpn.bio

import android.util.Log
import java.lang.StringBuilder
import com.fancy2110.app.qianlier.vpn.config.Config
import java.io.IOException
import java.nio.ByteBuffer
import java.nio.channels.SocketChannel
import kotlin.math.min

object BioUtil {
    private const val TAG: String = "BioUtil"

    @Throws(IOException::class)
    fun write(channel: SocketChannel, byteBuffer: ByteBuffer?): Int {
        val len = channel.write(byteBuffer)
        Log.i(TAG, String.format("write %d %s ", len, channel.toString()))
        return len
    }

    @Throws(IOException::class)
    fun read(channel: SocketChannel, byteBuffer: ByteBuffer?): Int {
        val len = channel.read(byteBuffer)
        if (Config.logRW) {
            Log.d(TAG, String.format("read %d %s ", len, channel.toString()))
        }

        return len
    }

    fun byteToString(data: ByteArray, off: Int, len: Int): String {
        val minLen = min(128, len)
        val sb = StringBuilder()
        for (i in off until off + minLen) {
            sb.append(String.format("%02x ", data[i]))
        }
        return sb.toString()
    }
}
