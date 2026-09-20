import { describe, expect, it } from "vitest";
import { clampProgress, formatProgressPercent } from "./splash";

describe("clampProgress", () => {
    it("keeps in-range values", () => {
        expect(clampProgress(0)).toBe(0);
        expect(clampProgress(0.72)).toBe(0.72);
        expect(clampProgress(1)).toBe(1);
    });

    it("clamps out-of-range values", () => {
        expect(clampProgress(-0.4)).toBe(0);
        expect(clampProgress(1.5)).toBe(1);
    });

    it("treats non-finite values as zero", () => {
        expect(clampProgress(Number.NaN)).toBe(0);
        expect(clampProgress(Number.POSITIVE_INFINITY)).toBe(0);
    });
});

describe("formatProgressPercent", () => {
    it("renders integer percentages", () => {
        expect(formatProgressPercent(0)).toBe("0%");
        expect(formatProgressPercent(0.72)).toBe("72%");
        expect(formatProgressPercent(1)).toBe("100%");
        expect(formatProgressPercent(0.126)).toBe("13%");
    });

    it("formats clamped values", () => {
        expect(formatProgressPercent(2)).toBe("100%");
        expect(formatProgressPercent(-1)).toBe("0%");
    });
});
