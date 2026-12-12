import React from "react";
import { useTranslation } from "react-i18next";
import { ShortcutInput } from "../ShortcutInput";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { OutputDeviceSelector } from "../OutputDeviceSelector";
import { ModelSettingsCard } from "./ModelSettingsCard";
import { useOsType } from "../../../hooks/useOsType";

const PLAYBACK_SHORTCUTS = [
  "play_pause",
  "seek_back",
  "seek_forward",
  "speed_down",
  "speed_up",
];

export const GeneralSettings: React.FC = () => {
  const { t } = useTranslation();
  const osType = useOsType();
  return (
    <div className="max-w-3xl w-full mx-auto space-y-6">
      <SettingsGroup title={t("settings.general.title")}>
        <ShortcutInput shortcutId="speak" />
      </SettingsGroup>
      <SettingsGroup
        title={t("settings.general.playback.title")}
        description={
          osType === "linux"
            ? t("settings.general.playback.descriptionLinux")
            : t("settings.general.playback.description")
        }
      >
        {PLAYBACK_SHORTCUTS.map((id) => (
          <ShortcutInput key={id} shortcutId={id} allowDisable={true} />
        ))}
      </SettingsGroup>
      <ModelSettingsCard />
      <SettingsGroup title={t("settings.sound.title")}>
        <OutputDeviceSelector />
      </SettingsGroup>
    </div>
  );
};
