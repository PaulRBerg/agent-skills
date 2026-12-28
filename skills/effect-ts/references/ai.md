# Effect AI

Core AI modules ship inside `effect` under `effect/ai` (`LanguageModel`, `Tool`, `Toolkit`, `Prompt`, `Chat`,
`Response`, `AiError`, `EmbeddingModel`, `Model`). Every module is `@stability unstable`. Providers live in
`@effect/ai-*` packages (`@effect/ai-openai`, `@effect/ai-anthropic`) at the same version as `effect`. Their `Generated`
API schemas are also unstable. Depend on the provider's `*LanguageModel` and `*Client` modules, not generated wire
types. Check the installed declarations for exact request and response options.

```ts
import { LanguageModel, Tool, Toolkit } from "effect/ai";
import { OpenAiClient, OpenAiLanguageModel } from "@effect/ai-openai";
```

## Tools

For a no-argument tool, omit `parameters`. It defaults to `Tool.EmptyParams`. Pass `Tool.EmptyParams` only when the
closed empty-object contract must be explicit. It is a record whose values are `Schema.Never`. Do not replace it with a
loose record.

Use `Tool.Parameters<T>`, `Tool.ParametersEncoded<T>`, `Tool.ParametersSchema<T>`, `Tool.Success<T>`, and
`Tool.Failure<T>` rather than reconstructing a tool's types. Use `setParameters` to derive a tool with another parameter
schema. `failureMode: "error"` (default) fails the calling Effect with the handler error. `"return"` captures failures
in the tool call result. From 4.0.7, pass `toModelOutput` to `Tool.make` or `Tool.dynamic` to send text, image, or file
parts to the model instead of the encoded result. The application still receives the typed result. From 4.1.3, tool
results encode with the success schema's JSON codec. A `Tool.dynamic` tool without a `success` schema must return a JSON
value, even with `toModelOutput`. Otherwise it fails with `ToolResultEncodingError`. For other values, declare
`success`, such as `Schema.Date`, or `Schema.Void` for `undefined`.

From 4.2.0, use `Toolkit.HandlerContext.modelOutput(parts)` for a handler-specific override on the final successful
result. When constructing a handler context manually, include `modelOutput`, such as `() => Effect.void` in a test stub.

From 4.1.5, `McpServer` puts `toModelOutput` parts in `content` and retains structured results in `structuredContent`.
From 4.2.0, toolkit tools whose success JSON Schema has top-level `type: "string"` omit `outputSchema` and
`structuredContent`. For MCP protocol `2026-07-28`, omit `schema` from `McpClient.callTool` for these tools and read
`content`.

Group tools with `Toolkit.make(...)`, provide handlers with `toolkit.toLayer({ ... })`, and pass the toolkit to
`LanguageModel.generateText`, `generateObject`, or `streamText`. AI failures are one `AiError` whose `reason` is tagged
(`RateLimitError`, `InvalidOutputError`, `ToolParameterValidationError`, ...). Handle one reason with
`Effect.catchReason("AiError", "<ReasonTag>", ...)`.

From 4.2.2, include `RequestRejectedError` when matching `AiErrorReason` exhaustively. It indicates a local rejection.
The experimental `LanguageModel.layerProviderTransformer` can wrap provider requests. `Chat` records response ID, model,
timestamp, finish reason, and token usage under `message.options["effect/ai"]`.

From 4.2.2, use `Tool.DeferLoading` for provider-neutral deferred tool loading. Anthropic defers tools only when the
request includes a tool search tool.

## OpenAI Structured Output

`OpenAiLanguageModel` config `strictJsonSchema` defaults to `true` for tools and response formats. Set
`strictJsonSchema: false` only when the selected model or a required schema construct cannot satisfy strict
structured-output requirements. To disable one tool instead, use `.annotate(Tool.Strict, false)`. The provider strips
this option before sending the request. Do not forward it as a top-level request field.

Supply request defaults through `OpenAiLanguageModel.layer({ model, config })` and scope overrides with
`OpenAiLanguageModel.withConfigOverride`. Before adding a provider workaround, inspect the installed provider source and
changelog so application code does not duplicate a fixed package concern.
