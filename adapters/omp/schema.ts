import { Type, type TSchema } from "typebox";
import { Check, Clean } from "typebox/value";

// Pi supplies TypeBox. Keep tool parameters and response validation on the
// same definitions as omp, including stripping undeclared response fields.
class Schema {
  constructor(readonly type: TSchema) {}

  min(value: number) { return this.type.type === "array" ? this.with({minItems:value}) : this.with({minLength:value}); }
  max(value: number) { return this.type.type === "array" ? this.with({maxItems:value}) : this.with({maxLength:value}); }
  int() { return new Schema(Type.Integer()); }
  positive() { return this.with({exclusiveMinimum:0}); }
  nonnegative() { return this.with({minimum:0}); }
  describe(description: string) { return this.with({description}); }
  optional() { return new Schema(Type.Optional(this.type)); }
  nullable() { return new Schema(Type.Union([this.type, Type.Null()])); }
  private with(options: object) { return new Schema({...this.type, ...options}); }

  parse(input: unknown) {
    const value = Clean(this.type, input);
    if (!Check(this.type, value)) throw new Error("Invalid Agora response");
    return value;
  }
}

export const schemas = {
  string: () => new Schema(Type.String()),
  number: () => new Schema(Type.Number()),
  boolean: () => new Schema(Type.Boolean()),
  unknown: () => new Schema(Type.Unknown()),
  literal: (value: string | boolean) => new Schema(Type.Literal(value)),
  enum: (values: readonly string[]) => new Schema(Type.Unsafe<string>({type:"string", enum:[...values]})),
  array: (items: Schema) => new Schema(Type.Array(items.type)),
  record: (keys: Schema, values: Schema) => new Schema(Type.Object(
    Object.fromEntries(keys.type.enum.map((key: string) => [key, values.type])),
    {additionalProperties:false},
  )),
  object: (fields: Record<string, Schema>) => new Schema(Type.Object(
    Object.fromEntries(Object.entries(fields).map(([name, field]) => [name, field.type])),
    {additionalProperties:false},
  )),
};
