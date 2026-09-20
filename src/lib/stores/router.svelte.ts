/**
 * Lightweight in-app route store for the seven nav destinations.
 *
 * The desktop app is a single Tauri window with no URL bar, so we keep state
 * in memory instead of pulling in a history router. The rail and title bar
 * read this store; deep-linking is not a product requirement.
 */
export type Route =
    | "proxy"
    | "capture"
    | "breakpoints"
    | "rewrite"
    | "scripts"
    | "devices"
    | "settings";

const ROUTES: Route[] = [
    "proxy",
    "capture",
    "breakpoints",
    "rewrite",
    "scripts",
    "devices",
    "settings",
];

export function isRoute(value: string | null | undefined): value is Route {
    return value != null && (ROUTES as string[]).includes(value);
}

class RouterStore {
    route = $state<Route>("proxy");

    goto(route: Route): void {
        this.route = route;
    }
}

export const router = new RouterStore();
