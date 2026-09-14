/**
 * Rich detail of the currently selected record, shared by every detail tab.
 *
 * Each tab previously fired its own get_traffic_detail request and kept its
 * own loading/error state; the single store below loads once per selection,
 * serves cached details instantly, and lets tabs stay declarative.
 */
import { trafficStore } from "$lib/stores/trafficStore";
import {
    getCachedTrafficDetail,
    loadTrafficDetail,
} from "$lib/services/trafficDetail";
import type { TrafficDetail, TrafficRecord } from "$lib/types/traffic";

class DetailStore {
    selectedId = $state<string | null>(
        trafficStore.getState().selectedId,
    );
    record = $state<TrafficRecord | undefined>(
        trafficStore
            .getState()
            .records.find((r) => r.id === trafficStore.getState().selectedId),
    );
    detail = $state<TrafficDetail | null>(null);
    loading = $state(false);
    error = $state("");
    private version = 0;

    constructor() {
        trafficStore.subscribe((state) => {
            const record = state.records.find(
                (r) => r.id === state.selectedId,
            );
            if (state.selectedId === this.selectedId) {
                this.record = record;
                return;
            }
            this.selectedId = state.selectedId;
            this.record = record;
            void this.load();
        });
        void this.load();
    }

    async load(): Promise<void> {
        const id = this.selectedId;
        const version = ++this.version;
        if (!id) {
            this.detail = null;
            this.loading = false;
            this.error = "";
            return;
        }
        const cached = getCachedTrafficDetail(id);
        if (cached !== undefined) {
            this.detail = cached;
            this.loading = false;
            this.error = "";
            return;
        }
        this.detail = null;
        this.loading = true;
        this.error = "";
        try {
            const data = await loadTrafficDetail(id);
            if (version === this.version) {
                this.detail = data;
                this.loading = false;
            }
        } catch (cause) {
            if (version === this.version) {
                this.error = String(cause);
                this.loading = false;
            }
        }
    }

    /** Replace the cached detail after a mutation (e.g. note save). */
    patch(patcher: (detail: TrafficDetail) => void): void {
        if (this.detail) patcher(this.detail);
    }
}

export const detailStore = new DetailStore();
