import { LogicalPosition } from "@tauri-apps/api/dpi";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { Menu, type MenuOptions } from "@tauri-apps/api/menu";
import { Pause, Play, RotateCcw, RotateCw, X } from "lucide-react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands } from "@/bindings";
import { TTS_SPEEDS } from "@/lib/utils/ttsSpeed";
import { PixelParrot } from "./PixelParrot";
import "./SpeakingOverlay.css";

type OverlayState = "processing" | "speaking";

interface ShowPayload {
  state: OverlayState;
  text: string | null;
}

interface ProgressPayload {
  /** Share of the speech played (0..1). */
  played: number;
  /** Share of the speech synthesized so far (0..1). */
  synthesized: number;
}

const NO_PROGRESS: ProgressPayload = { played: 0, synthesized: 0 };

/** "1.25", "1.5", "2": the speed without trailing zeros. */
const formatSpeed = (speed: number) => String(Math.round(speed * 100) / 100);

/** The last menu opened, released when the next one opens. */
let lastMenu: Menu | null = null;

/**
 * Opens a native menu at `button`. A native menu can extend past the
 * overlay's small window.
 */
async function openMenu(button: HTMLElement, items: MenuOptions["items"]) {
  const { left, top } = button.getBoundingClientRect();
  // Closing a menu also drops its items' click handlers, and a click can
  // arrive after `popup()` returns. So each menu stays until the next opens.
  await lastMenu?.close();
  const menu = await Menu.new({ items });
  lastMenu = menu;
  await menu.popup(new LogicalPosition(left, top));
}

export default function SpeakingOverlay() {
  const { t } = useTranslation();
  const [visible, setVisible] = useState(false);
  const [state, setState] = useState<OverlayState>("processing");
  const [text, setText] = useState("");
  const [paused, setPaused] = useState(false);
  const [speed, setSpeed] = useState(1);
  const [progress, setProgress] = useState<ProgressPayload>(NO_PROGRESS);

  useEffect(() => {
    const listeners: Promise<UnlistenFn>[] = [
      listen<ShowPayload>("show-overlay", ({ payload }) => {
        setState(payload.state);
        if (payload.state === "processing") {
          setPaused(false);
          setProgress(NO_PROGRESS);
        } else if (payload.text) {
          setText(payload.text);
        }
        setVisible(true);
      }),
      listen("hide-overlay", () => setVisible(false)),
      listen<string>("overlay-text", ({ payload }) => setText(payload)),
      listen<boolean>("tts-pause-state", ({ payload }) => setPaused(payload)),
      listen<number>("tts-speed-changed", ({ payload }) => setSpeed(payload)),
      listen<ProgressPayload>("tts-progress", ({ payload }) =>
        setProgress(payload),
      ),
    ];
    return () => {
      listeners.forEach((listener) => listener.then((unlisten) => unlisten()));
    };
  }, []);

  const togglePause = async () => {
    const result = await commands.toggleTtsPause();
    if (result.status === "ok") setPaused(result.data);
  };

  // The speed applies to the speech playing at once. The backend then sends
  // `tts-speed-changed`, which updates the button.
  const openSpeedMenu = (button: HTMLElement) =>
    openMenu(
      button,
      TTS_SPEEDS.map((value) => ({
        text: t("overlay.speedValue", { speed: formatSpeed(value) }),
        checked: value === speed,
        action: () => void commands.changeTtsSpeedSetting(value),
      })),
    );

  const speaking = state === "speaking";
  const pauseLabel = paused ? t("overlay.resume") : t("overlay.pause");
  const speedLabel = t("overlay.speed", { speed: formatSpeed(speed) });

  return (
    <div className="overlay" data-visible={visible} data-state={state}>
      <PixelParrot />
      {/* A new element per caption is painted whole, so no bits of the
          previous caption stay on screen (seen with WebKitGTK on Linux). */}
      <p className="overlay-text" key={speaking ? text : "processing"}>
        {speaking ? text : t("overlay.processing")}
      </p>
      <div className="controls">
        <button
          type="button"
          className="control"
          onClick={() => commands.seekTts(false)}
          disabled={!speaking}
          title={t("overlay.skipBack")}
          aria-label={t("overlay.skipBack")}
        >
          <RotateCcw size={16} />
        </button>
        <button
          type="button"
          className="control"
          onClick={togglePause}
          disabled={!speaking}
          title={pauseLabel}
          aria-label={pauseLabel}
        >
          {paused ? (
            <Play size={16} fill="currentColor" strokeWidth={0} />
          ) : (
            <Pause size={16} fill="currentColor" strokeWidth={0} />
          )}
        </button>
        <button
          type="button"
          className="control"
          onClick={() => commands.seekTts(true)}
          disabled={!speaking}
          title={t("overlay.skipForward")}
          aria-label={t("overlay.skipForward")}
        >
          <RotateCw size={16} />
        </button>
        <button
          type="button"
          className="control speed"
          onClick={(event) => void openSpeedMenu(event.currentTarget)}
          disabled={!speaking}
          title={speedLabel}
          aria-label={speedLabel}
          aria-haspopup="menu"
        >
          {t("overlay.speedValue", { speed: formatSpeed(speed) })}
        </button>
        <button
          type="button"
          className="control"
          onClick={() => commands.cancelOperation()}
          title={t("overlay.stop")}
          aria-label={t("overlay.stop")}
        >
          <X size={16} />
        </button>
      </div>
      {speaking && (
        <div className="progress" aria-hidden="true">
          <div
            className="progress-synthesized"
            style={{ transform: `scaleX(${progress.synthesized})` }}
          />
          <div
            className="progress-played"
            style={{ transform: `scaleX(${progress.played})` }}
          />
        </div>
      )}
    </div>
  );
}
