import React, { useEffect } from "react";
import { listen } from "@tauri-apps/api/event";
import { useTranslation } from "react-i18next";
import { Dropdown } from "../ui/Dropdown";
import { SettingContainer } from "../ui/SettingContainer";
import { useSettings } from "../../hooks/useSettings";
import { useSettingsStore } from "../../stores/settingsStore";

export const TtsSpeed: React.FC = React.memo(() => {
  const { t } = useTranslation();
  const { getSetting, updateSetting, isUpdating } = useSettings();

  const ttsSpeed = getSetting("tts_speed") ?? 1.0;

  // The overlay and the speed shortcuts change the speed too.
  useEffect(() => {
    const unlisten = listen("tts-speed-changed", () =>
      useSettingsStore.getState().refreshSettings(),
    );
    return () => {
      unlisten.then((stop) => stop());
    };
  }, []);

  // 0.5x to 3x in steps of 0.25, as the speed shortcuts step.
  const options = Array.from({ length: 11 }, (_, i) => {
    const speed = 0.5 + i * 0.25;
    return { value: String(speed), label: `${speed.toFixed(2)}x` };
  });

  return (
    <SettingContainer
      title={t("settings.advanced.ttsSpeed.title")}
      description={t("settings.advanced.ttsSpeed.description")}
      tooltipPosition="bottom"
    >
      <Dropdown
        options={options}
        selectedValue={String(ttsSpeed)}
        onSelect={(value) => updateSetting("tts_speed", Number(value))}
        disabled={isUpdating("tts_speed")}
      />
    </SettingContainer>
  );
});
