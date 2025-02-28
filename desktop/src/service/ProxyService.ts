import { Channel, invoke } from '@tauri-apps/api/core';
import { onMounted, onUnmounted } from 'vue';

type ConnectionEvent =
    | {
        event: 'started';
        data: {
            url: string;
            downloadId: number;
            contentLength: number;
        };
    }
    | {
        event: 'progress';
        data: {
            downloadId: number;
            chunkLength: number;
        };
    }
    | {
        event: 'finished';
        data: {
            downloadId: number;
        };
    };

const onEvent = new Channel<ConnectionEvent>()
export const ProxyService = {

    /**
     * 建立连接的函数
     * 此函数目前为空，可能需要后续实现具体的连接逻辑
     */
    async connect() {
        // 这里可以添加建立连接的具体代码
        await invoke('download', { onEvent, });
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
    }
};






