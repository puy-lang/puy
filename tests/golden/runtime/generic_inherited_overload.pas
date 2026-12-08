program GenericInheritedOverload;

// Overload lookup preserves both kinds of method and hides farther same-kind signatures.
type
  TBase = class(TRefObject)
    function Lookup<T>(const Key: string): T; overload;
  end;
  TChild = class(TBase)
    function Lookup(const Key: string): string; overload;
  end;
  TLeaf = class(TChild)
    function Lookup<T>(const Key: string): T; overload;
  end;

function TBase.Lookup<T>(const Key: string): T;
begin
  WriteLn('base generic: ', Key);
  Result := Default(T);
end;

function TChild.Lookup(const Key: string): string;
begin
  Result := 'child regular: ' + Key;
end;

function TLeaf.Lookup<T>(const Key: string): T;
begin
  WriteLn('leaf generic: ', Key);
  Result := Default(T);
end;

begin
  var Child := TChild.Create;
  WriteLn(Child.Lookup('name'));
  WriteLn(Child.Lookup<Integer>('path'));
  var Leaf := TLeaf.Create;
  WriteLn(Leaf.Lookup('name'));
  WriteLn(Leaf.Lookup<Integer>('path'));
end.
