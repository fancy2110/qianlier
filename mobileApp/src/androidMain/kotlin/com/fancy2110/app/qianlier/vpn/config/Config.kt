package com.fancy2110.app.qianlier.vpn.config

object Config {
    //只代理本app的流量
    var testLocal: Boolean = false

    //配置dns
    var dns: String = "114.114.114.114"

    //io日志
    @JvmField
    @Deprecated("")
    var logRW: Boolean = false

    //ack日志
    @JvmField
    @Deprecated("")
    var logAck: Boolean = false
}





