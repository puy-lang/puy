// ===== Nullable<T> (docs/spec/stdlib/System/Nullable.md) =====

type
  // A value of T or no value (docs/spec/stdlib/System/Nullable.md). FHasValue comes first and
  // FValue second; without a value FValue is Default(T), so that two values without a value are
  // equal field by field and equal to Default(Nullable<T>). T cannot be a reference type (E0799).
  Nullable<T> = record
  private
    FHasValue: Boolean;
    FValue: T;
    function GetValue: T;
    class function TypeName: string; static;
  public
    function GetValueOrDefault: T; overload;
    function GetValueOrDefault(const ADefault: T): T; overload;
    procedure Clear;
    class operator Implicit(const AValue: T): Nullable<T>;
    property HasValue: Boolean read FHasValue;
    property Value: T read GetValue;
  end;
