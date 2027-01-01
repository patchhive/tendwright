// How HiveCore looks and sounds in this browser.
import { useEffect, useRef, useSyncExternalStore } from "react";

import { tell } from "./notices";

export interface Display {
  accent: "amber" | "cyan";
  scanline: boolean;
  /** A tone when a product goes down. */
  alarm: boolean;
}

const KEY = "hivecore.display";
const FIRST: Display = { accent: "amber", scanline: false, alarm: false };

function read(): Display {
  try {
    const saved = JSON.parse(window.localStorage.getItem(KEY) ?? "{}");
    return { accent: saved?.accent === "cyan" ? "cyan" : "amber", scanline: saved?.scanline === true, alarm: saved?.alarm === true };
  } catch {
    return FIRST;
  }
}

let display: Display | null = null;
const listeners = new Set<() => void>();
const current = () => (display ??= read());

export function setDisplay(change: Partial<Display>): void {
  display = { ...current(), ...change };
  try {
    window.localStorage.setItem(KEY, JSON.stringify(display));
  } catch {
    // It then lasts only until the page closes.
  }
  listeners.forEach((listener) => listener());
}

export function useDisplay(): Display {
  const now = useSyncExternalStore((listener) => { listeners.add(listener); return () => listeners.delete(listener); }, current);
  useEffect(() => {
    document.documentElement.dataset.hue = now.accent;
    document.documentElement.toggleAttribute("data-scanline", now.scanline);
  }, [now]);
  return now;
}

export function flip(key: "accent" | "scanline" | "alarm"): void {
  const before = current();
  if (key === "accent") setDisplay({ accent: before.accent === "amber" ? "cyan" : "amber" });
  else setDisplay({ [key]: !before[key] });
  const after = current();
  tell("neutral", key === "accent" ? `HiveCore is ${after.accent} now` : key === "scanline" ? `The scanline is ${after.scanline ? "on" : "off"}` : after.alarm ? "The alarm is on" : "The alarm is muted", key === "alarm" && after.alarm ? "It sounds when a specialist goes down while this page is open." : undefined, { label: "Undo", run: () => setDisplay(before) });
}

function sound() {
  try {
    const audio = new AudioContext();
    const tone = audio.createOscillator();
    const volume = audio.createGain();
    tone.type = "sawtooth";
    tone.frequency.setValueAtTime(660, audio.currentTime);
    tone.frequency.exponentialRampToValueAtTime(220, audio.currentTime + 0.5);
    volume.gain.setValueAtTime(0.0001, audio.currentTime);
    volume.gain.exponentialRampToValueAtTime(0.18, audio.currentTime + 0.04);
    volume.gain.exponentialRampToValueAtTime(0.0001, audio.currentTime + 0.55);
    tone.connect(volume).connect(audio.destination);
    tone.start();
    tone.stop(audio.currentTime + 0.6);
    tone.onended = () => void audio.close();
  } catch {
    // A browser that plays nothing still shows the message.
  }
}

/** `down` is null while the number is unknown, which is no change in either direction. */
export function useAlarm(on: boolean, down: number | null): void {
  const before = useRef<number | null>(null);
  useEffect(() => {
    if (down === null) return;
    const was = before.current;
    before.current = down;
    if (!on || was === null || down <= was) return;
    sound();
    tell("bad", down === 1 ? "A specialist went down" : `${down} specialists are down`);
  }, [down, on]);
}
