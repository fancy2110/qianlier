import { describe, expect, it } from "vitest";
import { hostHash, hostHue } from "./hostColor";

describe("hostHash", () => {
    it("is deterministic", () => {
        expect(hostHash("api.github.com")).toBe(hostHash("api.github.com"));
    });

    it("is case sensitive (callers normalize)", () => {
        expect(hostHash("API.GITHUB.COM")).not.toBe(hostHash("api.github.com"));
    });

    it("returns different hashes for different hosts", () => {
        expect(hostHash("a.example")).not.toBe(hostHash("b.example"));
    });
});

describe("hostHue", () => {
    it("is stable regardless of case/whitespace", () => {
        expect(hostHue("  API.GitHub.com ")).toBe(hostHue("api.github.com"));
    });

    it("returns a hue in the 0–360 wheel", () => {
        const hue = hostHue("cdn.shop.example");
        expect(hue).toBeGreaterThanOrEqual(0);
        expect(hue).toBeLessThanOrEqual(360);
    });

    it("distributes the fixture hosts across multiple hues", () => {
        const hosts = [
            "shop.example",
            "api.linear.app",
            "cdn.shop.example",
            "api.github.com",
            "cdn.jsdelivr.net",
            "stream.example.dev",
            "api.openai.com",
            "objects.r2.dev",
            "developer.apple.com",
            "r.jina.ai",
        ];
        const hues = new Set(hosts.map(hostHue));
        expect(hues.size).toBeGreaterThan(1);
    });
});
