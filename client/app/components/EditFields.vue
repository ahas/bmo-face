<template>
  <ElementFields :document="document" :target="target" v-on="elementHandlers" />
  <USeparator />
  <PartFields
    :part="part"
    :empty="empty"
    :chosen-node="chosenNode"
    :inside="inside"
    @change="(next) => emit('changePart', next)"
    @choose-node="(node) => emit('chooseNode', node)"
    @enter="(index) => emit('enter', index)"
    @leave="emit('leave')"
  />
  <USeparator />
  <EditPreview :document="document" :face="face" :mouth="mouth" />
  <template v-if="target.tab === 'talk'">
    <USeparator />
    <TuningFields :tuning="document.talk.tuning" @change="changeTuning" />
    <USeparator />
    <RestFields :document="document" @change="changeRest" />
  </template>
</template>

<script setup lang="ts">
import { FALLBACK_FACE } from "#faces";

import { isPair, partsOf, placeMeasured, setAnchorPlace, setAnchorTeeth, setCorners, setEyeVoice, setMirrored, setReach, setRestMinutes, setTuning } from "~/domain/edit";

import type { EyeVoice, FaceDocument, FaceName, Part, Point, Tuning } from "#faces";
import type { EditTarget, RestStage } from "~/domain/edit";

// The editor's fields beside the canvas, the same in the side panel and in the narrow screen's drawer
// (docs/face.md, 「The editor」): the element's own, the chosen part's, the preview and, on the talking
// set, its tuning and the rest.

const props = defineProps<{
  document: FaceDocument;
  target: EditTarget;
  part: Part | null;
  empty: boolean;
  chosenNode: number | null;
  inside: boolean;
}>();
const emit = defineEmits<{
  "update:document": [document: FaceDocument];
  changePart: [part: Part];
  chooseNode: [node: number | null];
  enter: [index: number];
  leave: [];
}>();

const face = computed<FaceName>(() => (props.target.tab === "faces" ? props.target.face : FALLBACK_FACE));
const mouth = computed<Part[] | null>(() => (props.target.tab === "talk" ? partsOf(props.document, props.target) : null));
const anchor = computed(() => (props.target.tab === "talk" ? props.target.anchor : 0));

function applyChange(change: (document: FaceDocument) => FaceDocument): void {
  emit("update:document", change(props.document));
}

// What the element's own fields change: a pair's mirroring, the eyes' reach and answer to the voice, a
// face's corners, and an anchor's place, its teeth and its measure.
const elementHandlers = {
  mirror: (mirror: boolean) => {
    const { target } = props;

    if (target.tab === "faces" && isPair(target.element)) {
      const element = target.element;

      applyChange((document) => setMirrored(document, target.face, element, mirror));
    }
  },
  reach: (reach: Point) => applyChange((document) => setReach(document, face.value, reach)),
  voice: (voice: EyeVoice) => applyChange((document) => setEyeVoice(document, face.value, voice)),
  corners: (corners: number) => applyChange((document) => setCorners(document, face.value, corners)),
  place: (at: Point) => applyChange((document) => setAnchorPlace(document, anchor.value, at)),
  teeth: (teeth: boolean) => applyChange((document) => setAnchorTeeth(document, anchor.value, teeth)),
  measure: () => applyChange((document) => placeMeasured(document, anchor.value)),
};

function changeTuning(key: string, value: Tuning[string]): void {
  applyChange((document) => setTuning(document, key, value));
}

function changeRest(stage: RestStage, minutes: number): void {
  applyChange((document) => setRestMinutes(document, stage, minutes));
}
</script>
