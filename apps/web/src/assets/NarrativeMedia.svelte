<script lang="ts">
  import Assets from './Assets.svelte';

  let { campaignId, invalidation = 0 }: { campaignId: string; invalidation?: number } = $props();
</script>

<Assets {campaignId} {invalidation} canManage narrative />
