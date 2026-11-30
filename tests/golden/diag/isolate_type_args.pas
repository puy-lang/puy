program IsolateTypeArgs;

// E0794 and E0795 (isolates.md 1.3): the type arguments of `TShared<T>`, `TFrozenDictionary<K, V>`
// and `TFrozenSet<T>` are transferable and hold no class; that of `TIsolateFunc<T>` is
// transferable. A frozen value inside is a reference and may be held.

uses
  System.SysUtils, Puy.Isolates, Puy.Collections;

type
  TNode = class
  end;
  THolder = record
    Name: string;
    Node: TNode;
  end;
  TConfig = record
    Name: string;
    Ports: TArray<Integer>;
  end;
  TWithProc = record
    Items: TArray<TProc>;
  end;

var
  Good: TShared<TConfig>;
  Nested: TShared<TShared<TConfig>>;
  Table: TFrozenDictionary<string, TShared<TConfig>>;
  Names: TFrozenSet<string>;
  F: TIsolateFunc<TConfig>;
  E: TIsolateFunc<Exception>;
  A: TShared<TNode>;
  B: TShared<THolder>;
  C: TFrozenSet<Exception>;
  D: TFrozenDictionary<string, TWithProc>;
  G: TIsolateFunc<TNode>;
  H: TShared<IInterface>;

begin
end.
