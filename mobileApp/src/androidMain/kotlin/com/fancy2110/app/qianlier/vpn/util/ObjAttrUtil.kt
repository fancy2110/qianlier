package com.fancy2110.app.qianlier.vpn.util

class ObjAttrUtil {
    private val objAttrs: MutableMap<Any, MutableMap<String, Any>> = HashMap()

    @Synchronized
    fun getAttr(obj: Any, k: String): Any? {
        val map = objAttrs[obj] ?: return null
        return map[k]
    }

    @Synchronized
    fun setAttr(obj: Any, k: String, value: Any) {
        val map = objAttrs.computeIfAbsent(obj) {
            HashMap()
        }
        map[k] = value
    }

    @Synchronized
    fun delAttr(obj: Any, k: String, value: Any?) {
        val map = objAttrs.computeIfAbsent(obj) { HashMap() }
        map.remove(k)
    }

    @Synchronized
    fun delObj(obj: Any) {
        objAttrs.remove(obj)
    }
}

