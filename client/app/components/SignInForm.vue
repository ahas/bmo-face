<template>
  <div class="flex min-h-dvh items-center justify-center p-4">
    <UCard class="w-full max-w-md">
      <template #header>
        <h1 class="text-xl font-semibold">{{ title }}</h1>
      </template>

      <form id="sign-in" class="flex flex-col gap-4" @submit.prevent="submit">
        <UFormField :label="t('face.signin.name')" name="name">
          <UInput v-model="name" class="w-full" autocomplete="username" required />
        </UFormField>
        <UFormField :label="t('face.signin.password')" name="password">
          <UInput v-model="password" class="w-full" type="password" autocomplete="current-password" required />
        </UFormField>
        <UFormField v-if="withDevice" :label="t('face.signin.device')" name="device">
          <UInput v-model="device" class="w-full" required />
        </UFormField>
        <p v-if="refusal" class="text-sm text-error">{{ refusal }}</p>
      </form>

      <template #footer>
        <div class="flex justify-end">
          <UButton type="submit" form="sign-in" :loading="busy" :label="t('face.signin.submit')" />
        </div>
      </template>
    </UCard>
  </div>
</template>

<script setup lang="ts">
// The sign-in form of both screens (docs/face.md, 「How a screen signs in」).

const props = defineProps<{
  title: string;
  /** Whether the screen asks for the name it is to stand under. */
  withDevice?: boolean;
  /** Signs in; answers the words of a refusal, or null. */
  signIn: (name: string, password: string, device: string) => Promise<string | null>;
}>();
const { t } = useI18n();

const name = ref("");
const password = ref("");
const device = ref(t("face.signin.device_default"));
const busy = ref(false);
const refusal = ref("");

async function submit(): Promise<void> {
  busy.value = true;
  refusal.value = "";

  const refused = await props.signIn(name.value.trim(), password.value, device.value.trim());

  busy.value = false;

  if (refused !== null) {
    refusal.value = refused;
    password.value = "";
  }
}
</script>
