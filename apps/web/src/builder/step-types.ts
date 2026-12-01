import type { BuildInput, BuilderOptions, Evaluation } from './api';

export type WizardStep = 'species' | 'class' | 'background' | 'abilities' | 'features' | 'proficiencies'
  | 'options' | 'hp' | 'spells' | 'equipment' | 'profile';

export type BuildChange = 'profile' | 'purchase-quantity';

export type StepProps = {
  campaignId: string;
  catalogRevision?: number;
  input: BuildInput;
  evaluation: Evaluation | null;
  options: BuilderOptions;
  disabled: boolean;
  pending?: boolean;
  onChange: (input: BuildInput, kind?: BuildChange) => void;
};
