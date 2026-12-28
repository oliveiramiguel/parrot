/** The speeds Parrot offers, in Settings and in the overlay: 0.5x to 3x in
 * steps of 0.25, as the speed shortcuts step (SPEED_STEPS in settings.rs). */
export const TTS_SPEEDS = Array.from({ length: 11 }, (_, i) => 0.5 + i * 0.25);
