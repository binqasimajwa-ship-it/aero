import logo from "../assets/aero-logo.png";

interface BrandLogoProps {
  /** Tailwind height class from the Stitch screen, e.g. "h-20". */
  className?: string;
}

/** AERO brand mark. The asset is the exact logo embedded in the Stitch exports. */
export function BrandLogo({ className = "h-14" }: BrandLogoProps) {
  return (
    <img
      src={logo}
      alt="AERO"
      draggable={false}
      className={`${className} w-auto object-contain mx-auto`}
    />
  );
}
