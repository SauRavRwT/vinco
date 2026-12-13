import { useApp } from "../lib/app-context";
import { glassAllowed } from "../lib/appearance";

/*
 * Displacement map for the liquid glass style. Red moves pixels sideways, green
 * up and down; mid-grey leaves them alone. The map is neutral in the middle and
 * bends only the rim, the way a thick pane of glass does.
 */
const map = `<svg xmlns="http://www.w3.org/2000/svg" width="400" height="200" preserveAspectRatio="none">
<defs><linearGradient id="x"><stop offset="0" stop-color="#f00"/><stop offset="1" stop-color="#000"/></linearGradient>
<linearGradient id="y" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#0f0"/><stop offset="1" stop-color="#000"/></linearGradient>
<filter id="b" x="-20%" y="-20%" width="140%" height="140%"><feGaussianBlur stdDeviation="9"/></filter></defs>
<rect width="400" height="200"/><rect width="400" height="200" fill="url(#x)"/>
<rect width="400" height="200" fill="url(#y)" style="mix-blend-mode:screen"/>
<rect x="14" y="14" width="372" height="172" rx="20" fill="#808000" filter="url(#b)"/></svg>`;

export function GlassFilter() {
  const { settings, low } = useApp();
  if (settings?.style !== "liquidGlass" || !glassAllowed(low)) return null;
  return (
    <svg aria-hidden className="pointer-events-none absolute size-0">
      <filter id="liquid-glass" x="0" y="0" width="1" height="1" primitiveUnits="objectBoundingBox" colorInterpolationFilters="sRGB">
        <feImage href={`data:image/svg+xml,${encodeURIComponent(map)}`} x="0" y="0" width="1" height="1" preserveAspectRatio="none" result="map" />
        <feGaussianBlur in="SourceGraphic" stdDeviation="0.006" result="soft" />
        <feDisplacementMap in="soft" in2="map" scale="0.12" xChannelSelector="R" yChannelSelector="G" />
      </filter>
    </svg>
  );
}
