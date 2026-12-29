import { router } from "@inertiajs/vue3";
import { expect, it, vi } from "vitest";
import { effectScope } from "vue";
import { useServerForm } from "./useServerForm";

vi.mock("@inertiajs/vue3", () => ({ router: { post: vi.fn() } }));

it("shows the server's errors on their field or on the form", async () => {
  vi.mocked(router.post).mockImplementation((_url, _data, options) => {
    options?.onError?.({ name: "Enter a name.", form: "Try later." });
    options?.onFinish?.({} as never);
  });
  const form = effectScope().run(() => useServerForm("/things", { name: "" }));
  if (!form) throw new Error("no form");

  await form.handleSubmit();

  expect(router.post).toHaveBeenCalledWith(
    "/things",
    { name: "" },
    expect.anything(),
  );
  expect(form.errors.name).toBe("Enter a name.");
  expect(form.field("").error).toBe("Try later.");
  expect(form.submitting.value).toBe(false);
});
