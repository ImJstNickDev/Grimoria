import type { BuildInput, BuilderOptions, Evaluation } from './api';

export type ChoiceStep = 'species' | 'class' | 'background' | 'abilities' | 'features' | 'proficiencies'
  | 'options' | 'hp' | 'spells' | 'equipment' | 'profile';
export type WizardStep = ChoiceStep | 'lineage' | 'level' | 'subclass';

export type BuildChange = 'profile' | 'purchase-quantity';

export type StepProps = {
  campaignId: string;
  catalogRevision?: number;
  catalogLoading?: boolean;
  catalogUnavailable?: boolean;
  input: BuildInput;
  evaluation: Evaluation | null;
  options: BuilderOptions;
  disabled: boolean;
  pending?: boolean;
  onChange: (input: BuildInput, kind?: BuildChange) => void;
};
