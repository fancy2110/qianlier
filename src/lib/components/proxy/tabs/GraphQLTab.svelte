<script lang="ts">
    import { detailStore } from "$lib/stores/detailStore.svelte";
    import CodePane from "$lib/components/proxy/detail/CodePane.svelte";
    import { bodyRecordText, parseBodyJson } from "$lib/utils/bodyContent";
    import type { ProxyTrafficDetail } from "$lib/types/traffic";
    import { i18n } from "$lib/i18n/index.svelte";

    const record = $derived(detailStore.record);
    const detail = $derived(detailStore.detail as ProxyTrafficDetail | null);

    const operationName = $derived(detail?.graphql_operation_name ?? "");
    const operationText = $derived(detail?.graphql_query ?? "");
    const opType = $derived.by(() => {
        const q = operationText.trimStart();
        if (q.startsWith("mutation")) return "MUTATION";
        if (q.startsWith("subscription")) return "SUBSCRIPTION";
        return "QUERY";
    });

    const variablesText = $derived.by(() => {
        const raw = detail?.graphql_variables;
        if (raw) {
            try {
                return JSON.stringify(JSON.parse(raw), null, 2);
            } catch {
                return raw;
            }
        }
        const parsed = parseBodyJson(detail?.request.body);
        if (parsed && typeof parsed === "object" && "variables" in parsed) {
            return JSON.stringify(
                (parsed as Record<string, unknown>).variables,
                null,
                2,
            );
        }
        return "";
    });

    const responseText = $derived.by(() => {
        const body = detail?.response?.body;
        const parsed = parseBodyJson(body);
        if (parsed === undefined) return bodyRecordText(body ?? null);
        if (parsed && typeof parsed === "object") {
            const obj = parsed as Record<string, unknown>;
            if (obj.data !== undefined || obj.errors !== undefined) {
                const parts: string[] = [];
                if (obj.data)
                    parts.push(
                        "/* data */\n" + JSON.stringify(obj.data, null, 2),
                    );
                if (obj.errors)
                    parts.push(
                        "/* errors */\n" + JSON.stringify(obj.errors, null, 2),
                    );
                return parts.join("\n\n");
            }
        }
        return JSON.stringify(parsed, null, 2);
    });
</script>

{#if record && detail}
    <div class="gql-op">
        <span class="optype">{opType}</span>
        <h3>{operationName}</h3>
    </div>
    <div class="gql-layout">
        <div class="gql-col">
            <CodePane
                title={i18n.t("wb.pane.operation")}
                text={operationText}
                kind="text"
                saveName="operation.graphql"
            />
            <CodePane
                title={i18n.t("wb.pane.variables")}
                text={variablesText}
                kind="json"
                saveName="variables.json"
            />
        </div>
        <CodePane
            title={i18n.t("wb.pane.gqlResponse")}
            text={responseText}
            kind="json"
            saveName="response.json"
        />
    </div>
{/if}
