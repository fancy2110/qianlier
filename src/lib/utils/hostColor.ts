/**
 * Deterministic per-host accent hue for the session tree.
 *
 * Hostnames are hashed onto a curated set of hues that are spread around the
 * color wheel so neighboring groups (e.g. api.github.com vs cdn.jsdelivr.net)
 * tend to land on visibly different colors. Components consume the hue via a
 * CSS custom property (`--host-hue`) and derive actual colors in oklch, so
 * dark/light theming stays entirely in CSS.
 */

// Evenly spaced wheel stops (plus one offset) avoiding near-duplicate hues.
const HOST_HUES = [
    18, // warm red/orange
    52, // amber
    92, // yellow-green
    145, // green
    178, // teal
    210, // azure
    245, // blue
    278, // violet
    312, // magenta
    340, // rose
] as const;

export function hostHash(input: string): number {
    // FNV-1a 32-bit with a final xorshift so the low bits (used by modulo
    // bucketing) are well mixed for short strings like hostnames.
    let hash = 0x811c9dc5;
    for (let i = 0; i < input.length; i += 1) {
        hash ^= input.charCodeAt(i);
        hash = Math.imul(hash, 0x01000193);
    }
    return (hash ^ (hash >>> 16) ^ (hash >>> 8)) >>> 0;
}

export function hostHue(host: string): number {
    const normalized = host.trim().toLowerCase();
    return HOST_HUES[hostHash(normalized) % HOST_HUES.length];
}
