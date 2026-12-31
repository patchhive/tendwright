import { useState } from "react";

import { BrandFrame } from "./frame";
import { ChooseStep } from "./setup-choose";
import { GitHubStep } from "./setup-github";
import { KeyStep } from "./setup-key";
import { ReadyStep } from "./setup-ready";

const STEPS = ["Your key", "GitHub", "Specialists", "Ready"];

/** The first visit to a new Tendwright. It is gone once there is a key. */
export function Setup({ setupCodeRequired, onDone }: { setupCodeRequired: boolean; onDone: () => void }) {
  const [step, setStep] = useState(0);
  return (
    <BrandFrame>
      <ol aria-label="Setup steps" className="setup-steps">
        {STEPS.map((name, index) => (
          <li aria-current={index === step ? "step" : undefined} data-reached={index <= step} key={name}>
            {name}
          </li>
        ))}
      </ol>
      {step === 0 && <KeyStep onDone={() => setStep(1)} setupCodeRequired={setupCodeRequired} />}
      {step === 1 && <GitHubStep onDone={() => setStep(2)} />}
      {step === 2 && <ChooseStep onDone={() => setStep(3)} />}
      {step === 3 && <ReadyStep onBack={() => setStep(1)} onDone={onDone} />}
    </BrandFrame>
  );
}
