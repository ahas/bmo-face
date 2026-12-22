<template>
  <UTooltip
    v-bind="$attrs"
    v-model:open="open"
    :text="text"
    :reference="reference"
    :data-bmo-tooltip="marker"
  >
    <slot />
  </UTooltip>
</template>

<script setup lang="ts">
import { claimPress } from "~/domain/long-press";
import { holdTouchTooltip, releaseTouchTooltip } from "~/domain/tooltips";

// The screens' one tooltip (docs/face.md, 「The screens' shared style」). A screen gives it the
// words; opening by a held finger, the lift that presses nothing, the next touch that puts it away
// and the placement belong here.
//
// A tooltip that stands on nothing of its own — the layer that shows text cut short — is given a
// reference instead of a target, and its open state is the screen's.

defineOptions({ inheritAttrs: false });

const props = withDefaults(
  defineProps<{
    text: string;
    /** What it stands on, when there is no target of its own to wrap. */
    reference?: Element | { getBoundingClientRect: () => DOMRect };
  }>(),
  { reference: undefined },
);

const open = defineModel<boolean>("open", { default: false });
const slots = useSlots();

// What this tooltip's target carries in the page, so a touch can tell whose press it is.
const marker = useId();
const TRIGGER = `[data-bmo-tooltip="${marker}"]`;

let openedByTouch = false;

function putAway(): void {
  openedByTouch = false;
  open.value = false;
  releaseTouchTooltip(putAway);
}

function byTouch(): void {
  openedByTouch = true;
  open.value = true;
  holdTouchTooltip(putAway);
}

watch(open, (standing) => {
  if (!standing) {
    openedByTouch = false;
    releaseTouchTooltip(putAway);
  } else if (openedByTouch) {
    holdTouchTooltip(putAway);
  }
});

onScopeDispose(() => releaseTouchTooltip(putAway));

// A finger held on the target opens this; the lift presses nothing.
onMounted(() => {
  if (!slots.default) {
    return;
  }

  const release = claimPress((event) => {
    const target = event.target instanceof Element ? event.target.closest(TRIGGER) : null;

    if (target === null) {
      return null;
    }

    return {
      target,
      fire: () => {
        byTouch();

        return true;
      },
    };
  });

  onScopeDispose(release);
});
</script>
