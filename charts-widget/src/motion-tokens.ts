export const motionTokens = {
  duration: { instant: 0.1, fast: 0.15, exit: 0.14, standard: 0.2, considered: 0.36 },
  ease: {
    enter: [0.16, 1, 0.3, 1],
    exit: [0.7, 0, 0.84, 0],
    standard: [0.22, 1, 0.36, 1],
    inOut: [0.65, 0, 0.35, 1],
  },
  spring: {
    responsive: { type: "spring", stiffness: 520, damping: 44 },
    gentle: { type: "spring", stiffness: 340, damping: 34 },
    snappy: { type: "spring", visualDuration: 0.2, bounce: 0 },
    smooth: { type: "spring", visualDuration: 0.3, bounce: 0 },
    morph: { type: "spring", visualDuration: 0.3, bounce: 0 },
    resize: { type: "spring", stiffness: 1156, damping: 68 },
    collapse: { type: "spring", stiffness: 1764, damping: 84 },
    roll: { type: "spring", visualDuration: 0.6, bounce: 0 },
  },
  stagger: { char: 0.016, word: 0.04, line: 0.08, item: 0.035 },
  blur: { subtle: 2, soft: 4, text: 8 },
} as const;

export const motionTokensV2 = {
  ...motionTokens,
  duration: { instant: 0.08, fast: 0.14, exit: 0.12, standard: 0.18, considered: 0.28 },
  spring: {
    ...motionTokens.spring,
    snappy: { type: "spring", visualDuration: 0.16, bounce: 0 },
    smooth: { type: "spring", visualDuration: 0.24, bounce: 0 },
    morph: { type: "spring", visualDuration: 0.24, bounce: 0 },
  },
  press: { scale: 0.97, icon: 0.97, wide: 0.985 },
} as const;

export function pressScale(fallback: number, kind: "base" | "icon" = "base"): string {
  return `var(--press-scale${kind === "icon" ? "-icon" : ""}, ${fallback})`;
}

export function morphFade(reduced: boolean) {
  const { duration, ease, stagger } = motionTokens;
  return {
    initial: reduced ? false as const : { opacity: 0 },
    animate: { opacity: 1 },
    exit: { opacity: 0, transition: { duration: reduced ? 0 : duration.instant, ease: "linear" as const } },
    transition: { duration: reduced ? 0 : duration.fast, delay: reduced ? 0 : stagger.item, ease: ease.enter },
  };
}
