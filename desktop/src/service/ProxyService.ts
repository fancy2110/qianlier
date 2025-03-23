import { Channel, invoke } from '@tauri-apps/api/core';
import { onMounted, onUnmounted } from 'vue';

type ConnectionEvent =
    | {
        event: 'started';
        data: {
            host: string;
            port: number;
        };
    }
    | {
        event: 'finished';
        data: {
            id: number;
        };
    };

const onEvent = new Channel<ConnectionEvent>()

export const ProxyService = {

    getInitialData() {
        // 这里可以是从配置文件、服务器等获取的初始化数据
        return {
            ipAddress: '127.0.0.1',
            port: 8080
        };
    },

    /**
     * 建立连接的函数
     * 此函数目前为空，可能需要后续实现具体的连接逻辑
     */
    connect() {
        console.log('Connecting to server');
        // 这里可以添加建立连接的具体代码
        const promise = invoke('connect', {});
        promise.then((res) => {
            console.log(res);
        })
    },
    // ConnectService 对象的结束标识

    setupChannelListener(): (() => void) {

        onEvent.onmessage = (event) => {
            // 处理接收到的消息
            console.log('Received message from channel:', event);
        };

        // 注册 Channel 监听
        invoke('listen_to_channel', { onEvent });

        return () => {
            // 清理监听
        };
    },

    setup() {
        // 封装为组合式函数
        onMounted(() => {
            const cleanup = ProxyService.setupChannelListener();
            // 组件卸载时清理监听
            onUnmounted(cleanup);
        });
    },


    saveConfig(config: any) {
        console.log('Saving config:', config);
        // 这里可以添加建立连接的具体代码
        const promise = invoke('save_config', { 'settings': config });
        promise.then((res) => {
            console.log("save config success:", res);
        }).catch((err) => {
            console.log("save config failed:", err);
        })
    }
};




