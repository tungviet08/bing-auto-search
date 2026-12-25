"use client";

import { useEffect, useRef, useState } from "react";
import { AnimatePresence, animate, motion, useInView, useMotionValue, useReducedMotion, useTransform, type MotionValue, type Transition, type Variants } from "motion/react";
import { motionTokens } from "../motion-tokens";
import styles from "./animated-counter.module.css";

export interface AnimatedCounterProps {
  value: number; label?: string; prefix?: string; suffix?: string; decimals?: number;
  animateOnView?: boolean;
  locale?: string;
  transition?: Transition;
}

type Part = { key: string; digit: number; order: number } | { key: string; text: string };

const DIGITS = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9];
const rise: Variants = { hidden: { opacity: 0, y: "0.3em", filter: `blur(${motionTokens.blur.soft}px)` }, shown: { opacity: 1, y: 0, filter: "blur(0px)", transition: { duration: motionTokens.duration.standard, ease: [...motionTokens.ease.enter] } }, gone: { opacity: 0, y: "-0.3em", filter: `blur(${motionTokens.blur.subtle}px)`, transition: { duration: motionTokens.duration.fast, ease: [...motionTokens.ease.standard] } } };
const fade: Variants = { hidden: { opacity: 0, y: 0, filter: "blur(0px)" }, shown: { opacity: 1, y: 0, filter: "blur(0px)", transition: { duration: motionTokens.duration.instant } }, gone: { opacity: 0, y: 0, filter: "blur(0px)", transition: { duration: motionTokens.duration.instant } } };
const reveal = motionTokens.spring.smooth;

function partsFor(value: number, decimals: number, locale: string): Part[] {
  const parts = new Intl.NumberFormat(locale, { minimumFractionDigits: decimals, maximumFractionDigits: decimals, numberingSystem: "latn" }).formatToParts(value);
  let place = parts.reduce((count, part) => count + (part.type === "integer" ? part.value.length : 0), 0);
  let fraction = 0;
  let order = 0;
  return parts.flatMap((part, index): Part[] => {
    if (part.type === "integer") return [...part.value].map(char => ({ key: `i${--place}`, digit: Number(char), order: order++ }));
    if (part.type === "fraction") return [...part.value].map(char => ({ key: `f${fraction++}`, digit: Number(char), order: order++ }));
    return [{ key: part.type === "group" ? `g${place}` : part.type === "decimal" ? "d" : `${part.type}${index}`, text: part.value }];
  });
}

function Glyph({ position, digit, base }: { position: MotionValue<number>; digit: number; base: number }) {
  const offset = useTransform(position, current => ((((digit - current) % base) + base * 1.5) % base) - base / 2);
  const y = useTransform(offset, current => `${current}em`);
  const opacity = useTransform(offset, current => { const distance = Math.abs(current); return distance >= 1 ? 0 : 1 - distance * distance; });
  return <motion.span className={styles.glyph} aria-hidden="true" style={{ y, opacity }}>{digit}</motion.span>;
}

export const digitPresence: Variants = {
  enter: { width: 0, opacity: 0 },
  center: { width: "auto", opacity: 1, transition: motionTokens.spring.morph },
  exit: { width: 0, opacity: 0, transition: motionTokens.spring.morph },
};

const presence = { initial: { width: 0, opacity: 0 }, animate: { width: "auto", opacity: 1 }, exit: { width: 0, opacity: 0 } };

export function useRollDirection(value: number) {
  const [last, setLast] = useState({ value, direction: 1 });
  if (last.value !== value) setLast({ value, direction: value < last.value ? -1 : 1 });
  return last.direction;
}

export function DigitFaces({ position, base = 10 }: { position: MotionValue<number>; base?: number }) {
  return DIGITS.slice(0, base).map(item => <Glyph key={item} position={position} digit={item} base={base} />);
}

type Wheel = { digit: number; target: number; revealed: boolean };

function turn(position: MotionValue<number>, state: Wheel, { digit, direction, reduced, base = 10, delay = 0, transition }: DigitProps) {
  if (state.digit === digit) {
    if (reduced && (position.isAnimating() || position.get() !== state.target)) position.jump(state.target);
    state.revealed = true;
    return;
  }
  state.target += direction < 0 && state.revealed ? -((state.digit - digit + base) % base) : (digit - state.digit + base) % base;
  state.digit = digit;
  if (reduced) position.jump(state.target);
  else animate(position, state.target, state.revealed ? transition ?? motionTokens.spring.smooth : { ...reveal, delay });
  state.revealed = true;
}

const frequency = 2 * Math.PI / (motionTokens.spring.roll.visualDuration * 1.2);
export function advanceRoll(state: { x: number; v: number }, target: number, dt: number) {
  const delta = state.x - target;
  const slope = state.v + frequency * delta;
  const decay = Math.exp(-frequency * dt);
  state.x = target + (delta + slope * dt) * decay;
  state.v = (state.v - frequency * slope * dt) * decay;
}

const reels = new WeakMap<Element, Wheel & { position: MotionValue<number>; value: number }>();

export function setReelPosition(node: Element | null, value: number) {
  const position = node && reels.get(node)?.position;
  if (position && position.get() !== value) position.set(value);
}

export function rollReel(node: Element | null, value: number, place: number, reduced: boolean) {
  const state = node && reels.get(node);
  if (!state || (state.value === value && !reduced)) return;
  const direction = value < state.value ? -1 : 1;
  state.value = value;
  turn(state.position, state, { digit: Math.floor(value / 10 ** place) % 10, direction, reduced });
}

export function DigitReel({ initial, value = initial, base = 10, bind }: { initial: number; value?: number; base?: number; bind?: (node: HTMLSpanElement | null) => void }) {
  const position = useMotionValue(initial);
  const state = useRef({ position, value, digit: initial, target: initial, revealed: true });
  return <span data-reel="" className={styles.reel} ref={node => {
    if (node) reels.set(node, state.current);
    bind?.(node);
  }}>
    <span className={styles.sizer}>0</span>
    <DigitFaces position={position} base={base} />
  </span>;
}

interface DigitProps {
  digit: number;
  direction: number;
  reduced: boolean;
  base?: number;
  armed?: boolean;
  delay?: number;
  transition?: Transition;
}

export function RollingDigit({ digit, direction, reduced, base = 10, armed = false, delay = 0, transition }: DigitProps) {
  const position = useMotionValue(armed ? 0 : digit);
  const wheel = useRef({ digit: armed ? 0 : digit, target: armed ? 0 : digit, revealed: !armed });
  useEffect(() => {
    if (!armed) turn(position, wheel.current, { digit, direction, reduced, base, delay, transition });
  }, [armed, base, delay, digit, direction, position, reduced, transition]);
  return <><span className={styles.sizer}>{digit}</span><DigitFaces position={position} base={base} /></>;
}

export function RollingTextDigits({ text, direction, reduced }: { text: string; direction: number; reduced: boolean }) {
  const chars = [...text];
  return chars.map((char, index) => /\d/.test(char)
    ? <span key={chars.length - index} className={styles.inlineColumn}>
        <RollingDigit digit={Number(char)} direction={direction} reduced={reduced} />
      </span>
    : <span key={`s${chars.length - index}`}>{char}</span>);
}

function Column(props: DigitProps) {
  return <motion.span className={styles.column} {...presence} transition={props.reduced ? { duration: 0 } : props.transition ?? motionTokens.spring.morph}>
    <RollingDigit {...props} />
  </motion.span>;
}

export function AnimatedCounter({ value, label, prefix = "", suffix = "", decimals = 0, animateOnView = false, locale = "en-US", transition }: AnimatedCounterProps) {
  const ref = useRef<HTMLSpanElement>(null);
  const inView = useInView(ref, { once: true, amount: .6 });
  const reduceMotion = !!useReducedMotion();
  const direction = useRollDirection(value);
  const parts = partsFor(value, decimals, locale);
  const text = `${prefix}${parts.map(part => "text" in part ? part.text : part.digit).join("")}${suffix}`;
  const armed = animateOnView && !inView;
  return <span ref={ref} className={styles.counter}>
    {label && <span className={styles.label}><span className={styles.labelSwap}><AnimatePresence mode="popLayout" initial={false}><motion.span key={label} className={styles.labelText} variants={reduceMotion ? fade : rise} initial="hidden" animate="shown" exit="gone">{label}</motion.span></AnimatePresence></span></span>}
    <span className={styles.srOnly}>{text}</span>
    <span className={styles.value} aria-hidden="true">
      {prefix && <span className={styles.symbol}>{prefix}</span>}
      <AnimatePresence initial={false}>
        {parts.map(part => "digit" in part
          ? <Column key={part.key} transition={transition} digit={part.digit} direction={direction} armed={armed} delay={0} reduced={reduceMotion} />
          : <motion.span key={part.key} className={styles.symbol} {...presence} transition={reduceMotion ? { duration: 0 } : transition ?? motionTokens.spring.morph}>{part.text}</motion.span>)}
      </AnimatePresence>
      {suffix && <span className={styles.symbol}>{suffix}</span>}
    </span>
  </span>;
}

export default AnimatedCounter;
