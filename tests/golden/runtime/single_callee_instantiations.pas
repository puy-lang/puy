program SingleCalleeInstantiations;

// Two instantiations of a generic class, one with a descendant overriding a method and one
// without: the first looks the method up, the second calls it directly, and the code of the two
// is not mixed up when the instantiations are shared (docs/design/inlining.md 3.13).

type
  TItem = class
  end;
  TOther = class
  end;

  TBox<T: class> = class
  public
    function Name: string; virtual;
    procedure Show;
  end;

  TItemBox = class(TBox<TItem>)
  public
    function Name: string; override;
  end;

function TBox<T>.Name: string;
begin
  Result := 'box';
end;

procedure TBox<T>.Show;
begin
  WriteLn(Name);
end;

function TItemBox.Name: string;
begin
  Result := 'item box';
end;

begin
  var A := TBox<TItem>.Create;
  var B: TBox<TItem> := TItemBox.Create;
  var C := TBox<TOther>.Create;
  A.Show;
  B.Show;
  C.Show;
  C.Free;
  B.Free;
  A.Free;
end.
