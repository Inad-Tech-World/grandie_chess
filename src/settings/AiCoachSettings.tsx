import { useCallback, useEffect, useState } from "react";
import {
  Accordion,
  Anchor,
  Autocomplete,
  Badge,
  Button,
  Card,
  Group,
  PasswordInput,
  SegmentedControl,
  Select,
  Slider,
  Stack,
  Switch,
  Text,
  TextInput,
  Tooltip,
} from "@mantine/core";
import { notifications } from "@mantine/notifications";
import { IconPlayerPlay } from "@tabler/icons-react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { commands, notifyError, tryCommand, type AiKeyInfo, type AiKeyStatus, type AiUsageSummary, type Verbosity } from "../lib/api";
import { credentialStore } from "../lib/platform";
import { useDebouncedField } from "../lib/useDebouncedField";
import { useAiKeys } from "../stores/aiKeys";
import { useSettings } from "../stores/settings";
import { CoachSelect } from "./CoachSelect";
import { COACH_LANGUAGES, setVoice, updateAi, updateCoach } from "./coachSettings";
import { ModelSelect } from "./ModelSelect";
import { ReviewEngineSelect } from "./ReviewEngineSelect";
import { choiceValue, currentChoice, naturalLabel, NATURAL_VOICES, parseChoice } from "../coach/naturalVoices";
import { findVoice, uniqueVoices, voiceId, voiceOptions } from "../coach/voices";
import { speakSample } from "./testVoice";
import { systemSpeechSupported, useSystemVoices } from "./useSystemVoices";

function money(n: number | null | undefined): string {
  return "$" + (n ?? 0).toFixed((n ?? 0) < 1 ? 3 : 2);
}

/** The coach's voice: natural voices (made by the online voice service),
 *  the computer's own, or none. One list, with a button to hear the choice. */
function VoiceSelect({ hasKey, testing, onTest }: { hasKey: boolean; testing: boolean; onTest: () => void }) {
  const { coach, ai } = useSettings((s) => s.settings);
  const systemVoices = useSystemVoices();
  const [model, voice] = [ai.ttsModel ?? "", ai.ttsVoice ?? ""];
  const current = currentChoice(coach.voiceOutput, coach.systemVoice, model, voice);

  const natural = NATURAL_VOICES.map((v) => ({ value: choiceValue({ kind: "natural", ...v }), label: v.label, disabled: !hasKey }));
  // A voice set under Advanced that isn't in the short list is still shown.
  if (current.kind === "natural" && !natural.some((o) => o.value === choiceValue(current))) {
    natural.unshift({ value: choiceValue(current), label: naturalLabel(model, voice), disabled: false });
  }
  const chosenSystem = findVoice(uniqueVoices(systemVoices), coach.systemVoice);
  const system = systemSpeechSupported()
    ? voiceOptions(systemVoices, coach.language ?? "English", coach.systemVoice).map((o) => ({
        value: choiceValue({ kind: "system", voice: o.value || null }),
        label: o.value ? o.label : "This computer's default voice",
      }))
    : [];
  const value = current.kind === "system" ? choiceValue({ kind: "system", voice: chosenSystem ? voiceId(chosenSystem) : null }) : choiceValue(current);

  return (
    <div>
      <Group align="flex-end" gap="xs" wrap="nowrap">
        <Select
          label="Voice"
          style={{ flex: 1 }}
          searchable
          allowDeselect={false}
          maxDropdownHeight={320}
          data={[
            { group: hasKey ? "Natural voices (online)" : "Natural voices (need the AI coach)", items: natural },
            ...(system.length ? [{ group: "This computer's voices (offline)", items: system }] : []),
            { group: "No voice", items: [{ value: choiceValue({ kind: "off" }), label: "Captions only" }] },
          ]}
          value={value}
          onChange={(v) => {
            const choice = v ? parseChoice(v) : null;
            if (choice) void setVoice(choice);
          }}
          nothingFoundMessage="No voice by that name"
        />
        <Button variant="default" leftSection={<IconPlayerPlay size={14} />} loading={testing} disabled={current.kind === "off"} onClick={onTest}>
          Play sample
        </Button>
      </Group>
      <Text size="xs" c="dimmed" mt={4}>
        {current.kind === "natural"
          ? "A natural voice is made online: what the coach says is sent to the voice service. Without a connection the computer's own voice speaks."
          : current.kind === "system"
            ? "The computer's own voices work offline but sound more mechanical than the natural ones."
            : "The coach writes what it has to say and stays silent."}
      </Text>
    </div>
  );
}

/** Any voice of the online voice model, by the service's own names (for
 *  models and voices outside the short list). */
function SpeakerSelect() {
  const ai = useSettings((s) => s.settings.ai);
  const [voices, setVoices] = useState<string[] | null>(null);
  const model = ai.ttsModel ?? "";

  useEffect(() => {
    setVoices(null);
  }, [model]);

  // Unique: the select refuses repeated options.
  const data = [...new Set(voices ?? [])];
  if (ai.ttsVoice && !data.includes(ai.ttsVoice)) data.unshift(ai.ttsVoice);
  return (
    <Select
      label="Speaker"
      description="All voices of the online voice model above, by the service's own names."
      searchable
      allowDeselect={false}
      data={data}
      value={ai.ttsVoice ?? null}
      onDropdownOpen={() => {
        if (voices || !model) return;
        commands
          .aiVoices(model)
          .then((r) => setVoices(r.status === "ok" ? r.data : []))
          .catch(() => setVoices([]));
      }}
      onChange={(v) => v && void updateAi({ ttsVoice: v })}
    />
  );
}

/** Settings → the coach and the AI models behind it. */
export function AiCoachSettings() {
  const { coach, ai } = useSettings((s) => s.settings);
  // `own`: the user saved their own key. `builtIn`: this copy of the app
  // comes with one, so the AI coach needs no setup.
  const own = useAiKeys((k) => k.own);
  const builtIn = useAiKeys((k) => k.builtIn);
  const keys: AiKeyStatus = { own, builtIn };
  const hasKey = own || builtIn;
  const [key, setKey] = useState("");
  const [saving, setSaving] = useState(false);
  const [keyInfo, setKeyInfo] = useState<AiKeyInfo | null>(null);
  const [usage, setUsage] = useState<AiUsageSummary | null>(null);
  const [testing, setTesting] = useState(false);
  const [language, setLanguage] = useDebouncedField(coach.language ?? "English", (v) => void updateCoach({ language: v.trim() || "English" }));
  const [visionModel, setVisionModel] = useDebouncedField(ai.visionModel ?? "@preset/document", (v) => void updateAi({ visionModel: v.trim() || "@preset/document" }));
  const [rate, setRate] = useState(coach.speechRate ?? 1);
  useEffect(() => setRate(coach.speechRate ?? 1), [coach.speechRate]);

  const refreshAccount = useCallback(async () => {
    const now = await useAiKeys.getState().refresh();
    if (!now.own && !now.builtIn) {
      setKeyInfo(null);
      setUsage(null);
      return now;
    }
    // Offline or a revoked key: just leave the numbers out. The balance is
    // only shown for the user's own key.
    const [info, spent] = await Promise.all([commands.aiKeyInfo(), commands.aiUsage(30)]);
    setKeyInfo(info.status === "ok" ? info.data : null);
    setUsage(spent.status === "ok" ? spent.data : null);
    return now;
  }, []);

  useEffect(() => {
    void refreshAccount();
  }, [refreshAccount]);

  async function saveKey(value: string) {
    setSaving(true);
    const ok = await tryCommand(commands.aiKeySet(value.trim()), "Key not saved");
    setSaving(false);
    if (ok === undefined) return;
    const saved = value.trim().length > 0;
    setKey("");
    const now = await refreshAccount();
    // The backend switches AI on with a key and off when none is left.
    const usable = now.own || now.builtIn;
    await updateAi({ enabled: usable });
    if (!usable && coach.voiceOutput === "cloud") await updateCoach({ voiceOutput: "system" });
    notifications.show({ color: "green", message: saved ? `OpenRouter key saved in your ${credentialStore}` : "OpenRouter key removed" });
  }

  async function testVoice() {
    setTesting(true);
    try {
      await speakSample({ output: coach.voiceOutput ?? "system", systemVoice: coach.systemVoice ?? null, rate: coach.speechRate ?? 1 });
    } catch (e) {
      notifyError("Couldn't play the voice", e);
    } finally {
      setTesting(false);
    }
  }

  const creditLine = keyInfo
    ? keyInfo.limit != null
      ? `Credits used: ${money(keyInfo.usage)} of ${money(keyInfo.limit)}`
      : `Credits used: ${money(keyInfo.usage)}${keyInfo.isFreeTier ? " (free tier)" : ""}`
    : null;

  const keyField = (
    <>
      <Group align="flex-end" gap="xs">
        <PasswordInput
          label="OpenRouter API key"
          placeholder={keys.own ? "•••••• (saved)" : "sk-or-…"}
          value={key}
          onChange={(e) => setKey(e.currentTarget.value)}
          style={{ flex: 1 }}
        />
        <Button onClick={() => void saveKey(key)} disabled={!key.trim()} loading={saving}>
          Save key
        </Button>
        {keys.own && (
          <Button variant="default" onClick={() => void saveKey("")} disabled={saving}>
            Remove key
          </Button>
        )}
      </Group>
      <Anchor size="xs" component="button" onClick={() => void openUrl("https://openrouter.ai/keys")}>
        Get a key at openrouter.ai/keys
      </Anchor>
    </>
  );

  return (
    <>
      <Card withBorder radius="lg" padding="lg">
        <Text fw={600} mb={4}>
          Coach
        </Text>
        <Text size="xs" c="dimmed" mb="sm">
          The coach shows ideas on the board and explains them out loud. Its chess always comes from an engine.
        </Text>
        <Stack gap="sm">
          <CoachSelect />
          <Group justify="space-between">
            <Text size="sm">How much the coach says</Text>
            <SegmentedControl
              aria-label="How much the coach says"
              value={coach.verbosity ?? "normal"}
              onChange={(v) => void updateCoach({ verbosity: v as Verbosity })}
              data={[
                { value: "brief", label: "Brief" },
                { value: "normal", label: "Normal" },
                { value: "detailed", label: "Detailed" },
              ]}
            />
          </Group>
          <Autocomplete
            label="Language"
            description="The coach speaks and writes in this language (AI explanations only; built-in ones are in English)."
            data={COACH_LANGUAGES}
            value={language}
            onChange={setLanguage}
          />
          <VoiceSelect hasKey={hasKey} testing={testing} onTest={() => void testVoice()} />
          {coach.voiceOutput !== "off" && (
            <div>
              <Text size="sm" mb={6}>
                Speaking speed
              </Text>
              <Slider
                aria-label="Speaking speed"
                min={0.5}
                max={2}
                step={0.1}
                value={rate}
                onChange={setRate}
                onChangeEnd={(v) => void updateCoach({ speechRate: v })}
                label={(v) => `${v.toFixed(1)}×`}
                marks={[
                  { value: 0.5, label: "Slow" },
                  { value: 1, label: "Normal" },
                  { value: 2, label: "Fast" },
                ]}
                mb="lg"
              />
            </div>
          )}
          <Switch
            label="Say the opponent's moves out loud"
            checked={coach.announceMoves ?? false}
            onChange={(e) => void updateCoach({ announceMoves: e.currentTarget.checked })}
          />
          <ReviewEngineSelect />
        </Stack>
      </Card>

      <Card withBorder radius="lg" padding="lg">
        <Group justify="space-between" mb="sm">
          <Text fw={600}>{keys.builtIn ? "AI coach" : "AI coach (OpenRouter)"}</Text>
          {keys.own ? (
            <Badge color="green" variant="light">
              OpenRouter key saved
            </Badge>
          ) : (
            keys.builtIn && (
              <Badge color="green" variant="light">
                Included
              </Badge>
            )
          )}
        </Group>
        <Stack gap="sm">
          <Text size="sm" c="dimmed">
            {keys.builtIn
              ? "The AI coach is included: it puts the engine's lines into its own words, answers your questions and understands your voice. Switched off, the coach still demonstrates every move with built-in explanations."
              : "With an OpenRouter key, the coach puts the engine's lines into its own words, answers your questions and understands your voice. Without one, it still demonstrates every move with built-in explanations."}
          </Text>
          {!keys.builtIn && keyField}
          <Tooltip label="Save an OpenRouter key first" disabled={hasKey}>
            <div>
              <Switch
                label="Use AI for the coach's words"
                description={`Positions, moves, recorded speech and the book passages you ask about are sent to OpenRouter (an AI service) while this is on.${keys.own ? " Requests are charged to your OpenRouter account." : ""}`}
                checked={hasKey && (ai.enabled ?? false)}
                disabled={!hasKey}
                onChange={(e) => void updateAi({ enabled: e.currentTarget.checked })}
              />
            </div>
          </Tooltip>
          {hasKey && (creditLine || usage) && (
            <Text size="xs" c="dimmed">
              {creditLine}
              {creditLine && usage ? " · " : ""}
              {usage ? `Last 30 days in Grandie: ${usage.requests} request${usage.requests === 1 ? "" : "s"}${keys.own ? `, ${money(usage.cost)}` : ""}` : ""}
            </Text>
          )}
          <Accordion variant="contained" radius="md" chevronPosition="left">
            {keys.builtIn && (
              <Accordion.Item value="own-key">
                <Accordion.Control>
                  <Text size="sm">Advanced: use my own OpenRouter key</Text>
                </Accordion.Control>
                <Accordion.Panel>
                  <Stack gap="xs">
                    <Text size="xs" c="dimmed">
                      Optional. Your own key is used instead of the included one, and requests are charged to your OpenRouter account.
                    </Text>
                    {keyField}
                  </Stack>
                </Accordion.Panel>
              </Accordion.Item>
            )}
            <Accordion.Item value="models">
              <Accordion.Control>
                <Text size="sm">Advanced: AI models</Text>
              </Accordion.Control>
              <Accordion.Panel>
                <Stack gap="sm">
                  <ModelSelect
                    label="Narration (fast)"
                    description="Words for the moves the coach shows on the board."
                    modality="text"
                    value={ai.narrateModel ?? ""}
                    onChange={(v) => void updateAi({ narrateModel: v })}
                  />
                  <ModelSelect
                    label="Answers and explanations"
                    description="Questions you ask the coach, and player profiles."
                    modality="text"
                    value={ai.explainModel ?? ""}
                    onChange={(v) => void updateAi({ explainModel: v })}
                  />
                  <ModelSelect label="Speech to text" description="Understands what you say." modality="transcription" value={ai.sttModel ?? ""} onChange={(v) => void updateAi({ sttModel: v })} />
                  <ModelSelect label="Online voice" description="Makes the natural voices. Another model has other voices: choose one under Speaker." modality="speech" value={ai.ttsModel ?? ""} onChange={(v) => void updateAi({ ttsModel: v })} />
                  <SpeakerSelect />
                  <TextInput
                    label="Reading books"
                    description="Reads scanned pages and picture diagrams of your books. An OpenRouter model that accepts pictures, or a preset such as @preset/document."
                    value={visionModel}
                    onChange={(e) => setVisionModel(e.currentTarget.value)}
                  />
                </Stack>
              </Accordion.Panel>
            </Accordion.Item>
          </Accordion>
        </Stack>
      </Card>
    </>
  );
}
