<script lang="ts">
  import BookOpen from '@lucide/svelte/icons/book-open';
  import KeyRound from '@lucide/svelte/icons/key-round';
  import MessageCircleQuestionMark from '@lucide/svelte/icons/message-circle-question-mark';
  import Dices from '@lucide/svelte/icons/dices';
  import Variable from '@lucide/svelte/icons/variable';
  import GitBranch from '@lucide/svelte/icons/git-branch';
  import Hourglass from '@lucide/svelte/icons/hourglass';
  import UserRoundCheck from '@lucide/svelte/icons/user-round-check';
  import UsersRound from '@lucide/svelte/icons/users-round';
  import Flag from '@lucide/svelte/icons/flag';
  import Sparkles from '@lucide/svelte/icons/sparkles';
  let { op, size = 20 }: { op: string; size?: number } = $props();
  const icons = { publish: BookOpen, reveal: KeyRound, prompt: MessageCircleQuestionMark, roll: Dices, set: Variable,
    branch: GitBranch, audience: UserRoundCheck, wait: Hourglass, sync: UsersRound, end: Flag };
  const Glyph = $derived(icons[op as keyof typeof icons] ?? Sparkles);
</script>

<Glyph {size} strokeWidth={1.7} aria-hidden="true" focusable="false" />
