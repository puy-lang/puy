program NullableReference;

// E0799 (stdlib/System/Nullable.md 5): the type argument of Nullable<T> cannot be a reference
// type (a class, an interface, a procedural type, a class reference), whose values have `nil`
// for no value. A generic definition writing Nullable<T> with its own type parameter is checked
// where it is instantiated.

type
  TNode = class
  end;
  TNodeClass = class of TNode;
  TLeaf = class
  end;

  TBox<T> = record
    Item: Nullable<T>;
  end;

function Wrap<T>(const V: T): Nullable<T>;
begin
  Result := V;
end;

var
  A: Nullable<TObject>;
  B: Nullable<IInterface>;
  C: Nullable<TProc>;
  D: Nullable<TNodeClass>;
  E: TBox<TNode>;
  F: TBox<Integer>;
begin
  Wrap<Integer>(1);
  Wrap<TLeaf>(nil);
end.
