import illustration from "../assets/illustrations/welcome-workspace.png";
import { BrandLogo } from "../components/BrandLogo";
import { Button } from "../components/Button";

interface WelcomeScreenProps {
  onGetStarted: () => void;
}

/** Screen 1 of 4: "Meet AERO." — pixel-for-pixel the Stitch Onboarding 1 layout. */
export function WelcomeScreen({ onGetStarted }: WelcomeScreenProps) {
  return (
    <main
      data-screen="welcome"
      className="flex-1 px-2xl py-2xl flex flex-col items-center justify-center text-center gap-xl bg-surface-container-lowest"
    >
      <div className="aero-enter-1 pt-xs">
        <BrandLogo className="h-20" />
      </div>

      <div className="aero-enter-2 w-full max-w-3xl">
        <div className="aero-float rounded-md overflow-hidden border border-outline-variant bg-surface-container-lowest shadow-sm">
          <img
            src={illustration}
            alt="Windows desktop workspace controlled by AERO with a floating AI command interface, cursor interaction ripples, and visual automation links"
            draggable={false}
            className="w-full h-80 object-cover object-center"
          />
        </div>
      </div>

      <div className="aero-enter-3 flex flex-col items-center gap-lg max-w-xl pb-sm">
        <div className="flex flex-col items-center gap-sm">
          <h1
            className="font-display text-display-lg-mobile md:text-display-lg text-on-surface text-balance"
            data-design-text-token="display-lg"
          >
            Meet AERO.
          </h1>
          <p
            className="font-body text-body-md text-on-surface-variant text-pretty max-w-lg"
            data-design-text-token="body-md"
          >
            Your intelligent desktop companion. Tell AERO what you need, and watch it get things done.
          </p>
        </div>

        <Button
          onClick={onGetStarted}
          iconRight="arrow_forward"
          data-testid="get-started-button"
          autoFocus
        >
          Get Started
        </Button>
      </div>
    </main>
  );
}
