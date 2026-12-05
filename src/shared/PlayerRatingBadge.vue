<script setup lang="ts">
import MaggotRating from "./MaggotRating.vue";
import StrengthRating from "./StrengthRating.vue";
import type { PlayerRating } from "./usePlayerRatings";

defineProps<{ rating?: PlayerRating; compact?: boolean; detailed?: boolean; gradeOnly?: boolean }>();
</script>

<template>
  <MaggotRating v-if="typeof rating === 'string'" :rating="rating" :numeric="compact" />
  <StrengthRating v-else-if="rating" :rating="rating" :compact="compact" :detailed="detailed" :grade-only="gradeOnly" />
</template>
