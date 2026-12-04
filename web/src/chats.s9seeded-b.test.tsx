// S9 seeded test, half b of the rounds (the test is in chats.s9seeded.test.kit.tsx; two files run side by side).
import { useHarness } from "./chats.test.kit.tsx";
import { s9Seeded } from "./chats.s9seeded.test.kit.tsx";

useHarness();
s9Seeded(1);
