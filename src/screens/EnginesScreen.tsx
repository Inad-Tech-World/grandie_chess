import { useEffect, useState } from "react";
import { Badge, Button, Card, Group, NumberInput, Progress, Radio, Select, SimpleGrid, Stack, Table, Text, Title, Tooltip, type NumberInputProps } from "@mantine/core";
import { IconCpu, IconDownload, IconFolderOpen, IconGauge, IconTrash } from "@tabler/icons-react";
import { open } from "@tauri-apps/plugin-dialog";
import { commands, notifyError, tryCommand, type AppInfo, type BackendResult, type EngineConfig, type NetworkEntry } from "../lib/api";
import { useEngines } from "../stores/engines";
import { formatBytes } from "../lib/format";
import { downloadFraction, useDownloads } from "../stores/downloads";
import { useSettings } from "../stores/settings";
import { isMac } from "../lib/platform";
import { useDebouncedField } from "../lib/useDebouncedField";
import { CoachSelect } from "../settings/CoachSelect";
import { SkeletonRows } from "../layout/Loading";

/** The coach an engine powers, if any. */
function coachOf(e: EngineConfig): string | null {
  if (e.id === "stockfish") return "Stockfish";
  if (e.kind === "lc0") return "Leela (AlphaZero-style)";
  return null;
}

/** A number field that saves after typing pauses (each save restarts engines). */
function SavedNumberInput({ value, onSave, ...props }: Omit<NumberInputProps, "value" | "onChange"> & { value: number | ""; onSave: (v: number | string) => void }) {
  const [local, setLocal] = useDebouncedField<number | string>(value, onSave);
  return <NumberInput {...props} value={local} onChange={setLocal} />;
}

type BackendChoice = { value: string; label: string; backend: string | null; opts: string | null };

// The lc0 build differs by platform: Metal and Accelerate on macOS, DirectML
// and ONNX Runtime on Windows (see src-tauri/src/engine/platform.rs).
const GPU = isMac ? { backend: "metal", name: "Metal" } : { backend: "onnx-dml", name: "DirectML" };
// ONNX Runtime uses one CPU thread unless told otherwise; this matches the benchmark.
const ONNX_CPU_THREADS = Math.max(1, (typeof navigator === "undefined" ? 2 : navigator.hardwareConcurrency || 2) - 1);

const BACKENDS: BackendChoice[] = [
  { value: "auto", label: "Automatic (lc0 chooses)", backend: null, opts: null },
  ...[0, 1, 2].map((i) => ({ value: `gpu-${i}`, label: `${GPU.name}, GPU ${i}`, backend: GPU.backend, opts: `gpu=${i}` })),
  ...(isMac
    ? [
        { value: "blas", label: "CPU (Accelerate)", backend: "blas", opts: null },
        { value: "eigen", label: "CPU (Eigen)", backend: "eigen", opts: null },
      ]
    : [{ value: "onnx-cpu", label: "CPU (ONNX Runtime)", backend: "onnx-cpu", opts: `threads=${ONNX_CPU_THREADS}` }]),
];

function backendKey(backend: string | null, opts: string | null): string {
  if (!backend) return "auto";
  if (backend === GPU.backend) return `gpu-${(opts ?? "gpu=0").replace("gpu=", "")}`;
  return backend;
}

export function EnginesScreen() {
  const { networks, progress, refresh, download } = useDownloads();
  const { settings, update, load } = useSettings();
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [bench, setBench] = useState<BackendResult[] | null>(null);
  const [benchRunning, setBenchRunning] = useState(false);
  const engines = useEngines((s) => s.engines);
  const refreshEngines = useEngines((s) => s.refresh);
  const [installing, setInstalling] = useState(false);

  useEffect(() => {
    void refresh();
    void refreshEngines();
    commands
      .appInfo()
      .then(setInfo)
      .catch((e) => notifyError("Could not read the app details", e));
  }, [refresh, refreshEngines]);

  async function installStockfish() {
    setInstalling(true);
    await tryCommand(commands.engineInstallStockfish(), "Could not install Stockfish");
    setInstalling(false);
    await refreshEngines();
  }

  async function addEngine() {
    const path = await open({ multiple: false, title: "Choose a UCI engine executable" });
    if (!path || Array.isArray(path)) return;
    await tryCommand(commands.engineAdd(path), "That file isn't a UCI chess engine");
    await refreshEngines();
  }

  const lc0 = engines.find((e) => e.kind === "lc0");
  const lc0Option = (name: string) => lc0?.options.find((o) => o.name === name)?.value;
  const setLc0Option = (name: string, value: string) => (lc0 ? setOption(lc0, name, value) : Promise.resolve());

  async function setOption(engine: EngineConfig, name: string, value: string) {
    const options = [...engine.options.filter((o) => o.name !== name), { name, value }];
    await tryCommand(commands.engineUpdate({ ...engine, options }));
    await refreshEngines();
  }

  async function detect() {
    setBenchRunning(true);
    const results = await tryCommand(commands.engineDetectBackend(), "Benchmark failed");
    setBenchRunning(false);
    if (results) {
      setBench(results);
      await load();
    }
  }

  async function remove(n: NetworkEntry) {
    await tryCommand(commands.networkDelete(n.id), "Could not delete");
    await refresh();
    await load();
  }

  const leela = networks.filter((n) => n.kind === "leela");
  const maia = networks.filter((n) => n.kind === "maia");
  const backendLabel = settings.backend
    ? `${settings.backend}${settings.backendOpts ? ` (${settings.backendOpts})` : ""}`
    : "lc0 default (not benchmarked)";

  const row = (n: NetworkEntry, selectable: boolean) => {
    const p = progress[n.id];
    const downloading = p && !p.done;
    return (
      <Table.Tr key={n.id}>
        {selectable && (
          <Table.Td w={36}>
            <Radio
              aria-label={`Use ${n.name} for full strength`}
              disabled={!n.installed}
              checked={settings.defaultNetwork === n.id}
              onChange={() => void update({ defaultNetwork: n.id })}
            />
          </Table.Td>
        )}
        <Table.Td>
          <Text size="sm" fw={500}>
            {n.name}
          </Text>
          <Text size="xs" c="dimmed">
            {n.description}
          </Text>
        </Table.Td>
        <Table.Td w={90}>
          <Text size="xs" c="dimmed" className="tabular">
            {formatBytes(n.size)}
          </Text>
        </Table.Td>
        <Table.Td w={170}>
          {n.installed ? (
            <Group gap={6} justify="flex-end">
              <Badge color="green" variant="light">
                Installed
              </Badge>
              <Tooltip label="Delete">
                <Button variant="subtle" color="gray" size="compact-sm" onClick={() => void remove(n)} aria-label={`Delete ${n.name}`}>
                  <IconTrash size={15} />
                </Button>
              </Tooltip>
            </Group>
          ) : downloading ? (
            <Progress value={downloadFraction(p) * 100} size="sm" />
          ) : (
            <Group justify="flex-end">
              <Button
                size="compact-sm"
                variant="light"
                leftSection={<IconDownload size={14} />}
                onClick={() => void download(n.id).catch((e) => notifyError("Download failed", e))}
              >
                Download
              </Button>
            </Group>
          )}
        </Table.Td>
      </Table.Tr>
    );
  };

  return (
    <div className="screen">
      <Title order={2} mb={4}>
        Engines
      </Title>
      <Text c="dimmed" mb="lg">
        Leela Chess Zero runs as a separate process inside Grandie. Networks are its "brains": download the ones you need.
      </Text>

      <Card withBorder radius="lg" padding="lg" mb="lg">
        <Group justify="space-between" align="flex-start">
          <div>
            <Group gap={8}>
              <IconCpu size={20} />
              <Text fw={600}>Leela Chess Zero 0.32</Text>
            </Group>
            <Text size="sm" c="dimmed" mt={4}>
              Backend: <b>{backendLabel}</b>
              {info && ` · ${isMac ? `${info.arch === "aarch64" ? "Apple Silicon" : "Intel"} Mac` : `Windows (${info.arch === "aarch64" ? "Arm64" : "x64"})`}`}
            </Text>
            {info && !info.lc0Path && (
              <Text size="sm" c="red" mt={4}>
                The lc0 engine binary is missing from this build.
              </Text>
            )}
          </div>
          <Button leftSection={<IconGauge size={16} />} variant="default" loading={benchRunning} onClick={() => void detect()} disabled={!leela.some((n) => n.installed)}>
            Find fastest backend
          </Button>
        </Group>
        <SimpleGrid cols={{ base: 1, sm: 4 }} mt="md" spacing="sm">
          <Select
            size="xs"
            label="Backend"
            value={backendKey(settings.backend, settings.backendOpts)}
            onChange={(v) => {
              const choice = BACKENDS.find((b) => b.value === v);
              if (choice) void update({ backend: choice.backend, backendOpts: choice.opts });
            }}
            data={BACKENDS.map((b) => ({ value: b.value, label: b.label }))}
            allowDeselect={false}
          />
          <SavedNumberInput
            size="xs"
            label="Search threads"
            description="Empty = automatic"
            min={1}
            max={32}
            value={settings.threads ?? ""}
            onSave={(v) => void update({ threads: v === "" ? null : Number(v) })}
          />
          <SavedNumberInput
            size="xs"
            label="Cache (positions)"
            description="NNCacheSize"
            min={100000}
            max={20000000}
            step={100000}
            thousandSeparator=","
            value={Number(lc0Option("NNCacheSize") ?? 2000000)}
            onSave={(v) => void setLc0Option("NNCacheSize", String(v || 2000000))}
          />
          <SavedNumberInput
            size="xs"
            label="Batch size"
            description="MinibatchSize, 0 = automatic"
            min={0}
            max={1024}
            value={Number(lc0Option("MinibatchSize") ?? 0)}
            onSave={(v) => void setLc0Option("MinibatchSize", String(v || 0))}
          />
        </SimpleGrid>
        {benchRunning && (
          <Text size="xs" c="dimmed" mt="sm">
            Timing every GPU and the CPU. This takes about a minute.
          </Text>
        )}
        {bench && (
          <Table mt="md" withRowBorders={false} verticalSpacing={4}>
            <Table.Tbody>
              {bench.map((r) => (
                <Table.Tr key={`${r.backend}-${r.backendOpts}`}>
                  <Table.Td>
                    <Text size="sm">
                      {r.backend}
                      {r.backendOpts ? ` (${r.backendOpts})` : ""}
                    </Text>
                  </Table.Td>
                  <Table.Td>
                    <Text size="sm" c="dimmed">
                      {r.device ?? (r.backend === "blas" ? "CPU (Accelerate)" : "")}
                    </Text>
                  </Table.Td>
                  <Table.Td ta="right">
                    <Text size="sm" className="tabular" c={r.error ? "dimmed" : undefined}>
                      {r.error ? "unavailable" : `${Math.round(r.nps ?? 0)} nps`}
                    </Text>
                  </Table.Td>
                </Table.Tr>
              ))}
            </Table.Tbody>
          </Table>
        )}
      </Card>

      <Card withBorder radius="lg" padding="lg" mb="lg">
        <Text fw={600} mb={4}>
          Coaches
        </Text>
        <Text size="sm" c="dimmed" mb="sm">
          The coach explains moves with one of two engines. Stockfish calculates concretely and runs fast on any computer. Leela Chess Zero
          is the open-source recreation of DeepMind's AlphaZero (AlphaZero itself was never released) and judges positions more by intuition.
        </Text>
        <SimpleGrid cols={{ base: 1, sm: 2 }} spacing="sm">
          <CoachSelect label="Default coach" />
        </SimpleGrid>
      </Card>

      <Stack gap="lg">
        <div>
          <Group justify="space-between" mb={6}>
            <Text fw={600}>Analysis engines</Text>
            <Group gap={6}>
              {!engines.some((e) => e.id === "stockfish") && (
                <Tooltip label="The official Stockfish 19 release, checked against its published checksum.">
                  <Button size="compact-sm" variant="light" leftSection={<IconDownload size={14} />} loading={installing} onClick={() => void installStockfish()}>
                    Install Stockfish 19
                  </Button>
                </Tooltip>
              )}
              <Button size="compact-sm" variant="default" leftSection={<IconFolderOpen size={14} />} onClick={() => void addEngine()}>
                Add engine…
              </Button>
            </Group>
          </Group>
          {installing && <Progress value={downloadFraction(progress["stockfish"]) * 100} size="xs" mb={6} />}
          <Card withBorder radius="lg" p={0}>
            {engines.length === 0 && (
              <div style={{ padding: 16 }}>
                <SkeletonRows rows={2} height={30} label="Loading engines" />
              </div>
            )}
            <Table verticalSpacing="sm" horizontalSpacing="md">
              <Table.Tbody>
                {engines.map((e) => {
                  const hasThreads = e.kind === "uci" && e.availableOptions.some((o) => o.name === "Threads");
                  const hasHash = e.kind === "uci" && e.availableOptions.some((o) => o.name === "Hash");
                  return (
                    <Table.Tr key={e.id}>
                      <Table.Td>
                        <Group gap={6}>
                          <Text size="sm" fw={500}>
                            {e.name}
                          </Text>
                          {coachOf(e) && (
                            <Badge size="sm" variant="light" color="grape">
                              Coach: {coachOf(e)}
                            </Badge>
                          )}
                        </Group>
                        <Text size="xs" c="dimmed" truncate maw={420}>
                          {e.kind === "lc0" ? `Bundled · network ${settings.defaultNetwork ?? "not chosen"}` : e.path}
                        </Text>
                      </Table.Td>
                      <Table.Td w={120}>
                        {hasThreads && (
                          <SavedNumberInput size="xs" label="Threads" min={1} max={64} value={Number(e.options.find((o) => o.name === "Threads")?.value ?? 1)} onSave={(v) => void setOption(e, "Threads", String(v || 1))} />
                        )}
                      </Table.Td>
                      <Table.Td w={120}>
                        {hasHash && (
                          <SavedNumberInput size="xs" label="Hash (MB)" min={16} max={8192} step={64} value={Number(e.options.find((o) => o.name === "Hash")?.value ?? 16)} onSave={(v) => void setOption(e, "Hash", String(v || 16))} />
                        )}
                      </Table.Td>
                      <Table.Td w={60}>
                        {e.kind !== "lc0" && (
                          <Tooltip label="Remove">
                            <Button variant="subtle" color="gray" size="compact-sm" aria-label={`Remove ${e.name}`} onClick={() => void tryCommand(commands.engineRemove(e.id)).then(refreshEngines)}>
                              <IconTrash size={15} />
                            </Button>
                          </Tooltip>
                        )}
                      </Table.Td>
                    </Table.Tr>
                  );
                })}
              </Table.Tbody>
            </Table>
          </Card>
        </div>
        <div>
          <Text fw={600} mb={6}>
            Leela networks
          </Text>
          <Text size="xs" c="dimmed" mb="xs">
            The selected network is used for full-strength play, hints and analysis.
          </Text>
          <Card withBorder radius="lg" p={networks.length ? 0 : "md"}>
            {networks.length ? (
              <Table verticalSpacing="sm" horizontalSpacing="md">
                <Table.Tbody>{leela.map((n) => row(n, true))}</Table.Tbody>
              </Table>
            ) : (
              <SkeletonRows rows={3} height={30} label="Loading networks" />
            )}
          </Card>
        </div>
        <div>
          <Text fw={600} mb={6}>
            Maia networks (human-like opponents)
          </Text>
          <Card withBorder radius="lg" p={networks.length ? 0 : "md"}>
            {networks.length ? (
              <Table verticalSpacing="sm" horizontalSpacing="md">
                <Table.Tbody>{maia.map((n) => row(n, false))}</Table.Tbody>
              </Table>
            ) : (
              <SkeletonRows rows={4} height={30} label="Loading networks" />
            )}
          </Card>
        </div>
      </Stack>
    </div>
  );
}
