<template>
  <SignInForm :title="t('face.edit.login.title')" :sign-in="submit" />
</template>

<script setup lang="ts">
// The editor's login, with a BMO web account (docs/face.md, 「How a screen signs in」).

const props = defineProps<{ login: (name: string, password: string) => Promise<"ok" | "wrong" | "failed"> }>();
const { t } = useI18n();

async function submit(name: string, password: string): Promise<string | null> {
  const result = await props.login(name, password);

  return result === "ok" ? null : t(`face.edit.login.${result}`);
}
</script>
