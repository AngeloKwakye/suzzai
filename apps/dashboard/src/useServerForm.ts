import type { Page } from "@inertiajs/core";
import { router } from "@inertiajs/vue3";
import { useForm } from "vael-form";

type Values = Record<string, string | number | boolean | null>;

/**
 * A form that the server validates. Errors named "form" belong to the whole
 * form, and are read with `field("").error`.
 */
export function useServerForm<T extends Values>(
  url: string | (() => string),
  defaultValues: T,
  onSuccess?: (page: Page) => void,
  /** Turns what the fields hold into what the server expects. */
  transform: (values: T) => Values = (values) => values,
) {
  return useForm<T>({
    validate: {},
    defaultValues,
    onSubmit: (values, { form }) =>
      new Promise<void>((resolve) => {
        router.post(
          typeof url === "string" ? url : url(),
          { ...transform(values as T) },
          {
            preserveScroll: true,
            onSuccess,
            onError: (errors) =>
              form.setErrors(
                Object.entries(errors).map(([name, message]) => ({
                  ...(name === "form" ? {} : { path: name }),
                  message: String(message),
                })) as Parameters<typeof form.setErrors>[0],
              ),
            onFinish: () => resolve(),
          },
        );
      }),
  });
}
