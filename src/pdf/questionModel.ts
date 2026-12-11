import { Channel, invoke } from "@tauri-apps/api/core";
import type { ModelProfile } from "../ModelHubDialog";

export async function requestEnglishTerms(requestId: string, profile: ModelProfile, key: string, prompt: string) {
  const output = new Channel<string>();
  output.onmessage = () => undefined;
  const response = await invoke<{ text: string }>("run_model", {
    requestId, profile: { ...profile, maxOutputTokens: Math.min(profile.maxOutputTokens, 160) },
    key, prompt, probe: false, fresh: false, output,
  });
  return response.text;
}
