<template>
  <SignInForm :title="t('face.signin.title')" with-device :sign-in="submit" />
</template>

<script setup lang="ts">
// Signing this screen in with a BMO account, once (docs/face.md, 「How a screen signs in」). The name
// given here is the one the screen stands under on BMO's account screen, where it is revoked.

const { t } = useI18n();
const { signIn } = useDevice();

async function submit(name: string, password: string, device: string): Promise<string | null> {
  const result = await signIn(name, password, device);

  return result.ok ? null : t(`face.signin.${result.reason}`);
}
</script>
