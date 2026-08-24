// Typed wrappers over the Tauri command surface. In a plain browser (vite dev
// without the shell) the invoke import fails and we fall back to defaults so the
// Hub still renders for iteration.

export type CleanupMode = "raw" | "local" | "open_ai" | "anthropic";
export type CleanupLevel = "none" | "light" | "medium" | "high";

export interface Settings {
  cleanup_mode: CleanupMode;
  cleanup_level: CleanupLevel;
  openai_model: string;
  // API root for "OpenAI" mode — leave blank for OpenAI itself, or point at
  // an OpenAI-compatible endpoint like OpenRouter (https://openrouter.ai/api/v1).
  openai_base_url: string;
  anthropic_model: string;
  sound_on_start: boolean;
}

export interface Status {
  accessibility: boolean;
  microphone: boolean;
  input_monitoring: boolean;
  has_openai_key: boolean;
  has_anthropic_key: boolean;
}

export interface StatsSummary {
  total_words: number;
  total_sessions: number;
  total_speaking_secs: number;
  avg_wpm: number;
  best_wpm: number;
  words_today: number;
  wpm_today: number;
  day_streak: number;
  time_saved_secs: number;
  last7_words: number[];
}

export const EMPTY_STATS: StatsSummary = {
  total_words: 0,
  total_sessions: 0,
  total_speaking_secs: 0,
  avg_wpm: 0,
  best_wpm: 0,
  words_today: 0,
  wpm_today: 0,
  day_streak: 0,
  time_saved_secs: 0,
  last7_words: [0, 0, 0, 0, 0, 0, 0],
};

export const DEFAULT_SETTINGS: Settings = {
  cleanup_mode: "open_ai",
  cleanup_level: "light",
  openai_model: "gpt-4o-mini",
  openai_base_url: "",
  anthropic_model: "claude-haiku-4-5",
  sound_on_start: true,
};

import type { InvokeArgs } from "@tauri-apps/api/core";

async function invoke<T>(cmd: string, args?: InvokeArgs): Promise<T> {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(cmd, args);
}

export async function getSettings(): Promise<Settings> {
  try {
    return await invoke<Settings>("get_settings");
  } catch {
    return DEFAULT_SETTINGS;
  }
}

export async function setSettings(settings: Settings): Promise<void> {
  try {
    await invoke<void>("set_settings", { settings });
  } catch {
    /* browser preview — no-op */
  }
}

export async function getStatus(): Promise<Status> {
  try {
    return await invoke<Status>("get_status");
  } catch {
    return {
      accessibility: true,
      microphone: true,
      input_monitoring: true,
      has_openai_key: false,
      has_anthropic_key: false,
    };
  }
}

export async function getStats(): Promise<StatsSummary> {
  try {
    const tz = new Date().getTimezoneOffset(); // minutes to add to local -> UTC
    return await invoke<StatsSummary>("get_stats", { tzOffsetMinutes: tz });
  } catch {
    return EMPTY_STATS;
  }
}

export async function requestMicrophone(): Promise<void> {
  try {
    await invoke<void>("request_microphone");
  } catch {
    /* browser preview */
  }
}

export async function requestAccessibility(): Promise<void> {
  try {
    await invoke<void>("request_accessibility");
  } catch {
    /* browser preview */
  }
}

export async function requestInputMonitoring(): Promise<void> {
  try {
    await invoke<void>("request_input_monitoring");
  } catch {
    /* browser preview */
  }
}

export async function setApiKey(provider: "openai" | "anthropic", key: string): Promise<void> {
  try {
    await invoke<void>("set_api_key", { provider, key });
  } catch {
    /* browser preview */
  }
}

// ── History ────────────────────────────────────────────────────────────────
export interface HistoryItem {
  ts_unix: number;
  text: string;
  app: string | null;
  words: number;
}

export async function getHistory(): Promise<HistoryItem[]> {
  try {
    return await invoke<HistoryItem[]>("get_history");
  } catch {
    return [];
  }
}

// ── Dictionary ───────────────────────────────────────────────────────────────
export interface DictEntry {
  correct: string;
  mishears: string[];
  auto: boolean;
}

export async function getDictionary(): Promise<DictEntry[]> {
  try {
    return await invoke<DictEntry[]>("get_dictionary");
  } catch {
    return [];
  }
}

export async function addDictionaryEntry(correct: string, mishears: string[]): Promise<void> {
  try {
    await invoke<void>("add_dictionary_entry", { correct, mishears });
  } catch {
    /* browser preview — no-op */
  }
}

export async function removeDictionaryEntry(correct: string): Promise<void> {
  try {
    await invoke<void>("remove_dictionary_entry", { correct });
  } catch {
    /* browser preview — no-op */
  }
}

// ── Snippets ─────────────────────────────────────────────────────────────────
export interface Snippet {
  id: string;
  trigger: string;
  expansion: string;
  enabled: boolean;
  created_at: number;
}

export const DEFAULT_SNIPPETS: Snippet[] = [
  {
    id: "default_email",
    trigger: "my email",
    expansion: "user@voiceflow.ai",
    enabled: true,
    created_at: Date.now(),
  },
  {
    id: "default_meeting",
    trigger: "my meeting link",
    expansion: "https://meet.google.com/abc-defg-hij",
    enabled: true,
    created_at: Date.now(),
  },
  {
    id: "default_signature",
    trigger: "insert signature",
    expansion: "Best regards,\nVoiceFlow User\nhttps://voiceflow.ai",
    enabled: true,
    created_at: Date.now(),
  },
];

export async function getSnippets(): Promise<Snippet[]> {
  try {
    return await invoke<Snippet[]>("get_snippets");
  } catch {
    return DEFAULT_SNIPPETS;
  }
}

export async function saveSnippet(snippet: Snippet): Promise<void> {
  try {
    await invoke<void>("save_snippet", { snippet });
  } catch {
    /* browser preview — no-op */
  }
}

export async function deleteSnippet(id: string): Promise<boolean> {
  try {
    return await invoke<boolean>("delete_snippet", { id });
  } catch {
    return true;
  }
}

// ── Prompts & Modes ──────────────────────────────────────────────────────────
export interface PromptPreset {
  id: string;
  name: string;
  description: string;
  system_prompt: string;
  category: "style" | "transform";
  is_builtin: boolean;
}

export interface PromptStore {
  active_prompt_id: string;
  presets: PromptPreset[];
}

export const DEFAULT_PROMPT_STORE: PromptStore = {
  active_prompt_id: "default",
  presets: [
    {
      id: "default",
      name: "Clean & Polished",
      description: "Removes filler words, false starts, and stutters while preserving your natural voice.",
      system_prompt: "You are an intelligent voice dictation assistant. Clean up verbal fillers (um, uh, like, you know), repetitions, and false starts. Preserve the speaker's original intent, tone, vocabulary, and meaning exactly. Output ONLY the cleaned transcript with proper punctuation and capitalization.",
      category: "style",
      is_builtin: true,
    },
    {
      id: "executive",
      name: "Executive & Formal",
      description: "Transforms rough speech into polished, professional executive communication.",
      system_prompt: "You are an executive writing assistant. Rewrite the spoken dictation into crisp, concise, professional business language suitable for leadership, clients, or formal correspondence. Fix all grammar and ensure a confident, professional tone. Output ONLY the final revised text.",
      category: "style",
      is_builtin: true,
    },
    {
      id: "bullets",
      name: "Actionable Bullets",
      description: "Converts spoken thoughts into clean, structured markdown bullet points.",
      system_prompt: "You are a note-taking assistant. Convert the spoken dictation into clear, concise, structured markdown bullet points highlighting key action items, decisions, and takeaways. Output ONLY the formatted bullet list.",
      category: "transform",
      is_builtin: true,
    },
    {
      id: "slack",
      name: "Casual / Slack",
      description: "Formats speech into friendly, natural, and concise chat messages.",
      system_prompt: "You are a communication assistant. Format the spoken input into casual, friendly, natural chat messages suitable for Slack, Discord, or Teams. Keep it punchy, friendly, and easy to read. Output ONLY the message text.",
      category: "style",
      is_builtin: true,
    },
    {
      id: "email",
      name: "Email Draft",
      description: "Structures speech into a complete email with Subject line and sign-off.",
      system_prompt: "You are an email assistant. Take the spoken thoughts and format them into a polished email draft with a clear Subject line, appropriate greeting, well-structured body paragraphs, and a professional sign-off. Output ONLY the email draft.",
      category: "transform",
      is_builtin: true,
    },
    {
      id: "grammar",
      name: "Strict Grammar Only",
      description: "Fixes spelling, punctuation, and capitalization without altering any phrasing.",
      system_prompt: "You are a transcription proofreader. Fix spelling, capitalization, and punctuation in the text without changing, rephrasing, or removing any of the user's actual words. Output ONLY the corrected text.",
      category: "style",
      is_builtin: true,
    },
  ],
};

export async function getPrompts(): Promise<PromptStore> {
  try {
    return await invoke<PromptStore>("get_prompts");
  } catch {
    return DEFAULT_PROMPT_STORE;
  }
}

export async function savePrompt(preset: PromptPreset): Promise<void> {
  try {
    await invoke<void>("save_prompt", { preset });
  } catch {
    /* browser preview — no-op */
  }
}

export async function deletePrompt(id: string): Promise<boolean> {
  try {
    return await invoke<boolean>("delete_prompt", { id });
  } catch {
    return true;
  }
}

export async function setActivePrompt(id: string): Promise<boolean> {
  try {
    return await invoke<boolean>("set_active_prompt", { id });
  } catch {
    return true;
  }
}

export async function testLlmTransform(prompt: string, text: string): Promise<string> {
  try {
    return await invoke<string>("test_llm_transform", { prompt, text });
  } catch (err: unknown) {
    throw new Error(err instanceof Error ? err.message : String(err));
  }
}

export async function startDictation(): Promise<void> {
  try {
    await invoke("start_dictation");
  } catch {
    /* browser fallback */
  }
}

export async function stopDictation(): Promise<void> {
  try {
    await invoke("stop_dictation");
  } catch {
    /* browser fallback */
  }
}


