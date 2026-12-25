"use client";

import { useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import type { CSSProperties, FocusEvent, KeyboardEvent, MouseEvent, PointerEvent, ReactNode } from "react";
import { createPortal } from "react-dom";
import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import type { Transition, Variants } from "motion/react";
import { motionTokensV2 as motionTokens } from "../motion-tokens";
import styles from "./user-menu.module.css";

export type UserMenuStatus = "available" | "busy" | "away" | "error";
export type ThemeChoice = "light" | "dark";

export interface UserMenuProps {
  name: string;
  subtitle: string;
  status: UserMenuStatus;
  theme: ThemeChoice;
  running: boolean;
  onThemeChange: (theme: ThemeChoice) => void;
  onOpenSettings: () => void;
  onOpenGuide: () => void;
  onLogin: () => void;
}

type Highlight = { top: number; height: number; glide: boolean };
type OpenReason = "first" | "last" | "pointer" | null;

const enter = [...motionTokens.ease.enter] as [number, number, number, number];
const exitEase = [0.4, 0, 1, 1] as [number, number, number, number];

const panelMotion: Variants = {
  closed: { opacity: 0, scale: 0.94 },
  open: { opacity: 1, scale: 1, transition: { ...motionTokens.spring.snappy, opacity: { duration: motionTokens.duration.fast, ease: enter } } },
  exit: { opacity: 0, scale: 0.97, transition: { duration: motionTokens.duration.instant, ease: exitEase } },
};
const stillMotion: Variants = {
  closed: { opacity: 0 },
  open: { opacity: 1, transition: { duration: motionTokens.duration.instant } },
  exit: { opacity: 0, transition: { duration: motionTokens.duration.instant } },
};
const rowMotion: Variants = {
  closed: { opacity: 0 },
  open: { opacity: 1, transition: { duration: motionTokens.duration.standard, ease: enter } },
};

const SunSvg = () => (
  <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    <circle cx="12" cy="12" r="4" /><path d="M12 2v2m0 16v2M4.93 4.93l1.41 1.41m11.32 11.32l1.41 1.41M2 12h2m16 0h2M4.93 19.07l1.41-1.41m11.32-11.32l1.41-1.41" />
  </svg>
);

const MoonSvg = () => (
  <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    <path d="M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z" />
  </svg>
);

const SettingsSvg = () => (
  <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    <circle cx="12" cy="12" r="3" />
    <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z" />
  </svg>
);

const HelpSvg = () => (
  <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    <circle cx="12" cy="12" r="10" /><path d="M9.09 9a3 3 0 0 1 5.83 1c0 2-3 3-3 3" /><line x1="12" y1="17" x2="12.01" y2="17" />
  </svg>
);

const UserSvg = () => (
  <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    <path d="M20 21v-2a4 4 0 0 0-4-4H8a4 4 0 0 0-4 4v2" /><circle cx="12" cy="7" r="4" />
  </svg>
);

const ChevronSvg = () => (
  <svg className={styles.chevron} width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    <path d="m6 9 6 6 6-6" />
  </svg>
);

function initialsOf(name: string) {
  const cleaned = (name || "").trim();
  if (!cleaned || cleaned === "Tài khoản") return "B";
  const parts = cleaned.split(/\s+/).filter(Boolean);
  if (parts.length === 1) return parts[0]!.slice(0, 1).toUpperCase();
  return (parts[0]![0]! + parts[parts.length - 1]![0]!).toUpperCase();
}

function Face({ name, status, size }: { name: string; status: UserMenuStatus; size: "sm" | "md" }) {
  return (
    <span className={styles.face} data-size={size}>
      <span className={styles.initials} aria-hidden="true">{initialsOf(name)}</span>
      <span className={styles.dot} data-status={status} aria-hidden="true" />
    </span>
  );
}

const getStops = (root: HTMLElement | null) => Array.from(root?.querySelectorAll<HTMLElement>("[data-stop]") ?? []);
function focusStop(stop: HTMLElement | undefined) {
  if (!stop) return;
  const target = stop.dataset.stop === "group" ? stop.querySelector<HTMLElement>('[aria-checked="true"]') ?? stop.querySelector<HTMLElement>("button") : stop;
  target?.focus({ preventScroll: true });
}

export function UserMenu({
  name,
  subtitle,
  status,
  theme,
  running,
  onThemeChange,
  onOpenSettings,
  onOpenGuide,
  onLogin,
}: UserMenuProps) {
  const id = useId();
  const menuId = `${id}-menu`;
  const triggerId = `${id}-trigger`;
  const reduced = !!useReducedMotion();
  const [open, setOpenState] = useState(false);
  const [highlight, setHighlight] = useState<Highlight | null>(null);
  const pointerMove = useRef(false);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const surfaceRef = useRef<HTMLDivElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const reason = useRef<OpenReason>(null);

  function setOpen(next: boolean, why: OpenReason = null) {
    reason.current = next ? why : null;
    setHighlight(null);
    setOpenState(next);
  }
  function close(returnFocus: boolean) {
    setOpen(false);
    if (returnFocus) triggerRef.current?.focus({ preventScroll: true });
  }

  useEffect(() => {
    if (!open) return;
    const why = reason.current;
    reason.current = null;
    if (!why) return;
    const raf = requestAnimationFrame(() => {
      const stops = getStops(listRef.current);
      if (why === "first") focusStop(stops[0]);
      else if (why === "last") focusStop(stops.at(-1));
      else surfaceRef.current?.focus({ preventScroll: true });
    });
    return () => cancelAnimationFrame(raf);
  }, [open]);

  useLayoutEffect(() => {
    if (!open) return;
    const place = () => {
      const panel = surfaceRef.current, trigger = triggerRef.current;
      if (!panel || !trigger) return;
      const rect = trigger.getBoundingClientRect();
      const width = panel.offsetWidth, height = panel.offsetHeight;
      const left = Math.min(Math.max(12, rect.right - width), window.innerWidth - width - 12);
      const below = rect.bottom + 8;
      const top = below + height > window.innerHeight - 12 && rect.top - 8 - height > 12 ? rect.top - 8 - height : below;
      panel.style.left = `${left}px`;
      panel.style.top = `${top}px`;
      const originX = rect.right - 20 - left;
      panel.style.setProperty("--origin-x", `${Math.min(Math.max(0, originX), width)}px`);
      panel.style.setProperty("--origin-y", top < rect.top ? `${height}px` : "0px");
    };
    place();
    window.addEventListener("resize", place);
    window.addEventListener("scroll", place, true);
    return () => {
      window.removeEventListener("resize", place);
      window.removeEventListener("scroll", place, true);
    };
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (event: globalThis.PointerEvent) => {
      const target = event.target as Node;
      if (surfaceRef.current?.contains(target) || triggerRef.current?.contains(target)) return;
      setOpen(false);
    };
    document.addEventListener("pointerdown", onPointerDown, true);
    return () => document.removeEventListener("pointerdown", onPointerDown, true);
  }, [open]);

  function onListFocus(event: FocusEvent<HTMLDivElement>) {
    const stop = event.target instanceof HTMLElement ? event.target.closest<HTMLElement>("[data-stop]") : null;
    if (!stop) { setHighlight(null); return; }
    setHighlight((current) => ({ top: stop.offsetTop, height: stop.offsetHeight, glide: current !== null && pointerMove.current }));
  }

  function onItemPointerMove(event: PointerEvent<HTMLElement>) {
    if (event.pointerType === "touch") return;
    pointerMove.current = true;
    if (document.activeElement !== event.currentTarget) event.currentTarget.focus({ preventScroll: true });
  }
  function onListPointerMove(event: PointerEvent<HTMLElement>) {
    if (event.pointerType === "touch" || !highlight) return;
    const group = event.target instanceof HTMLElement ? event.target.closest<HTMLElement>('[data-stop="group"]') : null;
    if (!group || group.contains(document.activeElement)) return;
    setHighlight(null);
    surfaceRef.current?.focus({ preventScroll: true });
  }
  function onListPointerLeave(event: PointerEvent<HTMLElement>) {
    if (event.pointerType === "touch") return;
    setHighlight(null);
    surfaceRef.current?.focus({ preventScroll: true });
  }

  function onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    pointerMove.current = false;
    const stops = getStops(listRef.current);
    const active = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const current = active?.closest<HTMLElement>("[data-stop]") ?? null;
    const index = current ? stops.indexOf(current) : -1;
    const step = (to: HTMLElement | undefined) => { event.preventDefault(); focusStop(to); };
    switch (event.key) {
      case "ArrowDown": return step(stops[(index + 1) % stops.length]);
      case "ArrowUp": return step(stops[index <= 0 ? stops.length - 1 : index - 1]);
      case "Home": return step(stops[0]);
      case "End": return step(stops.at(-1));
      case "Escape": case "Tab": event.preventDefault(); return close(true);
      case "ArrowLeft": case "ArrowRight": {
        if (current?.dataset.stop !== "group") return;
        event.preventDefault();
        const segments = Array.from(current.querySelectorAll<HTMLButtonElement>('[role="menuitemradio"]'));
        const at = Math.max(0, segments.findIndex((s) => s.getAttribute("aria-checked") === "true"));
        const next = segments[(at + (event.key === "ArrowRight" ? 1 : -1) + segments.length) % segments.length];
        next?.focus({ preventScroll: true });
        next?.click();
        return;
      }
    }
  }

  function onTriggerClick(event: MouseEvent<HTMLButtonElement>) {
    if (open) { close(false); return; }
    setOpen(true, event.detail === 0 ? "first" : "pointer");
  }
  function onTriggerKeyDown(event: KeyboardEvent<HTMLButtonElement>) {
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    event.preventDefault();
    setOpen(true, event.key === "ArrowDown" ? "first" : "last");
  }

  const glide: Transition = highlight?.glide && !reduced ? motionTokens.spring.snappy : { duration: 0 };
  const row = reduced ? undefined : rowMotion;
  const themeIndex = theme === "dark" ? 1 : 0;
  const themeOptions: { value: ThemeChoice; label: string; icon: ReactNode }[] = [
    { value: "light", label: "Sáng", icon: <SunSvg /> },
    { value: "dark", label: "Tối", icon: <MoonSvg /> },
  ];

  const panel = (
    <AnimatePresence>
      {open && (
        <motion.div
          key="panel"
          ref={surfaceRef}
          id={menuId}
          role="menu"
          aria-labelledby={triggerId}
          tabIndex={-1}
          onKeyDown={onKeyDown}
          className={styles.panel}
          variants={reduced ? stillMotion : panelMotion}
          initial="closed"
          animate="open"
          exit="exit"
        >
          <motion.div className={styles.header} variants={row}>
            <Face name={name} status={status} size="md" />
            <div className={styles.identity}>
              <div className={styles.nameRow}><span className={styles.name}>{name}</span></div>
              <span className={styles.email}>{subtitle}</span>
            </div>
          </motion.div>
          <div ref={listRef} className={styles.list} onFocus={onListFocus} onPointerMove={onListPointerMove} onPointerLeave={onListPointerLeave}>
            <motion.span
              className={styles.highlight}
              aria-hidden="true"
              initial={false}
              animate={highlight ? { y: highlight.top, height: highlight.height, opacity: 1 } : { opacity: 0 }}
              transition={{ default: glide, opacity: { duration: reduced ? 0 : motionTokens.duration.instant } }}
            />
            <div className={styles.separator} role="separator" />
            <motion.button type="button" role="menuitem" tabIndex={-1} className={styles.item} data-stop="item" variants={row} onPointerMove={onItemPointerMove} onClick={() => { close(true); onOpenSettings(); }}>
              <span className={styles.icon} aria-hidden="true"><SettingsSvg /></span>
              <span className={styles.itemLabel}>Cài đặt &amp; Hẹn giờ</span>
            </motion.button>
            <motion.button type="button" role="menuitem" tabIndex={-1} className={styles.item} data-stop="item" variants={row} onPointerMove={onItemPointerMove} onClick={() => { close(true); onOpenGuide(); }}>
              <span className={styles.icon} aria-hidden="true"><HelpSvg /></span>
              <span className={styles.itemLabel}>Hướng dẫn &amp; Có gì mới</span>
            </motion.button>
            <div className={styles.separator} role="separator" />
            <motion.div className={styles.row} data-stop="group" variants={row}>
              <span className={styles.icon} aria-hidden="true">{theme === "dark" ? <MoonSvg /> : <SunSvg />}</span>
              <span className={styles.rowLabel} aria-hidden="true">Giao diện</span>
              <div className={styles.segments} role="group" aria-label="Giao diện" style={{ "--index": themeIndex, "--count": 2 } as CSSProperties}>
                <span className={styles.thumb} aria-hidden="true" />
                {themeOptions.map((opt) => (
                  <button
                    key={opt.value}
                    type="button"
                    role="menuitemradio"
                    tabIndex={-1}
                    aria-checked={opt.value === theme}
                    aria-label={opt.label}
                    title={opt.label}
                    className={styles.segment}
                    onClick={() => onThemeChange(opt.value)}
                  >
                    {opt.icon}
                  </button>
                ))}
              </div>
            </motion.div>
            <div className={styles.separator} role="separator" />
            <motion.button type="button" role="menuitem" tabIndex={-1} className={styles.item} data-stop="item" variants={row} disabled={running} onPointerMove={onItemPointerMove} onClick={() => { close(true); onLogin(); }}>
              <span className={styles.icon} aria-hidden="true"><UserSvg /></span>
              <span className={styles.itemLabel}>{name === "Tài khoản" ? "Đăng nhập Microsoft" : "Kiểm tra tài khoản"}</span>
            </motion.button>
          </div>
        </motion.div>
      )}
    </AnimatePresence>
  );

  return (
    <span className={styles.root}>
      <button
        ref={triggerRef}
        id={triggerId}
        type="button"
        className={styles.trigger}
        data-state={open ? "open" : "closed"}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls={open ? menuId : undefined}
        aria-label={`Menu tài khoản, ${name}`}
        onClick={onTriggerClick}
        onKeyDown={onTriggerKeyDown}
      >
        <Face name={name} status={status} size="sm" />
        <span className={styles.triggerName}>{name}</span>
        <ChevronSvg />
      </button>
      {createPortal(panel, document.body)}
    </span>
  );
}

export default UserMenu;
