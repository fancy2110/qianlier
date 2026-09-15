/**
 * User-authored session marks: favorites (stars) and tags, plus the
 * session-list quick filters (favOnly + tagFilter AND-set).
 *
 * Mirrors the prototype's FAV / TAGS maps. Persisted per device in
 * localStorage (the backend traffic corpus is shared; marks are a
 * local, per-install annotation layer).
 */
const FAV_KEY = "ql-favs";
const TAGS_KEY = "ql-tags";

function safeParse(raw: string | null): string[] {
    if (!raw) return [];
    try {
        const v = JSON.parse(raw);
        return Array.isArray(v) ? v.filter((x) => typeof x === "string") : [];
    } catch {
        return [];
    }
}

function loadFavs(): Set<string> {
    let ids: string[] = [];
    try {
        ids = safeParse(window.localStorage.getItem(FAV_KEY));
    } catch {
        ids = [];
    }
    if (ids.length === 0) ids = ["design-2", "design-17"];
    return new Set(ids);
}

function loadTags(): Map<string, string[]> {
    const map = new Map<string, string[]>();
    let raw: Record<string, unknown> = {};
    try {
        raw = JSON.parse(window.localStorage.getItem(TAGS_KEY) || "{}");
    } catch {
        raw = {};
    }
    if (raw && typeof raw === "object") {
        for (const [id, v] of Object.entries(raw)) {
            if (Array.isArray(v)) {
                const t = v.filter((x) => typeof x === "string");
                if (t.length) map.set(id, t);
            }
        }
    }
    if (map.size === 0) {
        // Seed demo corpus so tag filtering is visible out of the box.
        map.set("design-2", ["checkout", "regression"]);
        map.set("design-5", ["slow", "api"]);
        map.set("design-17", ["regression"]);
    }
    return map;
}

class SessionMarksStore {
    favorites = $state<Set<string>>(loadFavs());
    tagsByRecord = $state<Map<string, string[]>>(loadTags());
    /** Quick-filter: only favorites. */
    favOnly = $state(false);
    /** Quick-filter: selected tags combined with AND. */
    tagFilter = $state<Set<string>>(new Set());
    /** Free-text query (host/path), owned by trafficStore filter but the
     *  search box strips in-progress "#token" fragments before applying. */

    private saveFavs() {
        try {
            window.localStorage.setItem(
                FAV_KEY,
                JSON.stringify([...this.favorites]),
            );
        } catch {
            /* storage unavailable — session-only marks */
        }
    }

    private saveTags() {
        try {
            window.localStorage.setItem(
                TAGS_KEY,
                JSON.stringify(Object.fromEntries(this.tagsByRecord)),
            );
        } catch {
            /* storage unavailable */
        }
    }

    isFav(id: string): boolean {
        return this.favorites.has(id);
    }

    toggleFav(id: string): boolean {
        const next = new Set(this.favorites);
        const on = next.has(id);
        if (on) next.delete(id);
        else next.add(id);
        this.favorites = next;
        this.saveFavs();
        return !on;
    }

    tagsOf(id: string): string[] {
        return this.tagsByRecord.get(id) ?? [];
    }

    /** All tags across the given records with occurrence counts. */
    tagCounts(records: { id: string }[]): [string, number][] {
        const counts = new Map<string, number>();
        const visible = new Set(records.map((r) => r.id));
        for (const [id, tags] of this.tagsByRecord) {
            if (!visible.has(id)) continue;
            for (const t of tags) counts.set(t, (counts.get(t) ?? 0) + 1);
        }
        return [...counts.entries()].sort((a, b) =>
            b[1] - a[1] || a[0].localeCompare(b[0]),
        );
    }

    /** Set the full tag list for a record (normalized + deduped). */
    setTags(id: string, tags: string[]) {
        const clean = [
            ...new Set(
                tags
                    .map((t) => t.trim().toLowerCase())
                    .filter((t) => /^[\p{L}\p{N}_.-]+$/u.test(t)),
            ),
        ];
        const next = new Map(this.tagsByRecord);
        if (clean.length) next.set(id, clean);
        else next.delete(id);
        this.tagsByRecord = next;
        this.saveTags();
    }

    addTag(id: string, tag: string): void {
        const t = tag.trim().toLowerCase();
        if (!t || this.tagsOf(id).includes(t)) return;
        this.setTags(id, [...this.tagsOf(id), t]);
    }

    removeTag(id: string, tag: string): void {
        this.setTags(
            id,
            this.tagsOf(id).filter((t) => t !== tag),
        );
    }

    toggleFavOnly(): void {
        this.favOnly = !this.favOnly;
    }

    hasTagFilter(tag: string): boolean {
        return this.tagFilter.has(tag);
    }

    addTagFilter(tag: string): void {
        if (this.tagFilter.has(tag)) return;
        this.tagFilter = new Set(this.tagFilter).add(tag);
    }

    removeTagFilter(tag: string): void {
        if (!this.tagFilter.has(tag)) return;
        const next = new Set(this.tagFilter);
        next.delete(tag);
        this.tagFilter = next;
    }

    clearTagFilter(): void {
        this.tagFilter = new Set();
    }

    /** AND-match a record's tags against the active tag filter. */
    matchesTags(id: string): boolean {
        if (this.tagFilter.size === 0) return true;
        const tags = this.tagsOf(id);
        for (const want of this.tagFilter) if (!tags.includes(want)) return false;
        return true;
    }
}

export const sessionMarks = new SessionMarksStore();
