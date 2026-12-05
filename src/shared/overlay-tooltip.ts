import type { InjectionKey } from "vue";

export interface OverlayTooltip {
  bounds(): { width: number; height: number; panelTop: number; originTop: number; panelLeft: number; panelHeight: number; screenTop: number };
  fit(top: number, bottom: number): void;
  release(): void;
}
export const overlayTooltipKey: InjectionKey<OverlayTooltip> = Symbol("overlayTooltip");
