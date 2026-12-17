import { defineRule, type Context, type SourceCode } from "@oxlint/plugins";

interface CommentContext {
  readonly sourceCode: Pick<SourceCode, "getAllComments">;
  readonly report: Context["report"];
}

export const noComments = defineRule({
  create(context: CommentContext) {
    return {
      Program() {
        for (const comment of context.sourceCode.getAllComments()) {
          if (comment.type === "Shebang") continue;
          context.report({
            node: comment,
            message: "Remove the comment and express the intent in code.",
          });
        }
      },
    };
  },
});
