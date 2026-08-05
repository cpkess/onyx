import type { ButtonHTMLAttributes, ReactNode } from "react";

/**
 * The app's button.
 *
 * Before this existed there were 108 `<button>` elements and no shared
 * definition, so each one respecified its own padding, text colour, hover and
 * disabled handling. That is how the codebase ended up with three different
 * opacities for the same hover and four type sizes between 10px and 14px: not
 * because anyone chose differently, but because there was nothing to choose.
 *
 * Variants are the three that were already being written by hand:
 *
 * - `primary`   one per view at most — the action the view exists for
 * - `secondary` a real action, but not the point of the view
 * - `ghost`     toolbar and list affordances; reads as text until hovered
 *
 * Focus is deliberately absent here: `styles.css` gives every button a
 * focus-visible ring, so a button cannot opt out of being keyboard-visible.
 */

export type ButtonVariant = "primary" | "secondary" | "ghost";
export type ButtonSize = "xs" | "sm" | "md" | "lg";

const VARIANT: Record<ButtonVariant, string> = {
  primary:
    "bg-[var(--onyx-accent)] font-medium text-white hover:opacity-90",
  secondary:
    "bg-[var(--onyx-fill)] text-[color:var(--onyx-text)] hover:bg-[var(--onyx-fill-hover)]",
  ghost: "text-[color:var(--onyx-muted)] onyx-hoverable",
};

/* Four steps, taken from the sizes already in use rather than invented: the
 * editor toolbar's tool buttons, the compact actions in the Atoms and Night
 * panels, the standard panel action, and the one hero button on the welcome
 * screen. Radius grows with the control so the corner stays proportionate. */
const SIZE: Record<ButtonSize, string> = {
  xs: "rounded px-1.5 py-0.5 text-xs",
  sm: "rounded-md px-2 py-1 text-xs",
  md: "rounded-md px-3 py-1.5 text-sm",
  lg: "rounded-lg px-5 py-2.5",
};

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: ButtonVariant;
  size?: ButtonSize;
  children: ReactNode;
}

export function Button({
  variant = "secondary",
  size = "md",
  className = "",
  type = "button",
  ...rest
}: ButtonProps) {
  return (
    <button
      // Default to "button": a bare <button> inside a form submits it, which is
      // never what these want.
      type={type}
      className={`${SIZE[size]} ${VARIANT[variant]} disabled:pointer-events-none disabled:opacity-40 ${className}`}
      {...rest}
    />
  );
}
