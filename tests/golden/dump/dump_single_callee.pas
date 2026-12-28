program DumpSingleCallee;

// Which virtual calls are made directly (docs/design/inlining.md 3.13): the ones whose callee is
// the same for every class the receiver may be of.

type
  TAnimal = class
  private
    FLegs: Integer;
  public
    // No class overrides it: called directly, and inlined
    function Legs: Integer; virtual;
    // `TBird` overrides it: looked up through a `TAnimal`, called directly through a `TBird`
    function Name: string; virtual;
    // Only a class the program does not use overrides it: called directly
    function Sound: string; virtual;
  end;

  TBird = class(TAnimal)
  public
    function Name: string; override;
  end;

  TUnused = class(TAnimal)
  public
    function Sound: string; override;
  end;

  // Abstract, with one implementation, and no instance of the class itself: called directly
  TSource = class abstract
  public
    function Next: Integer; virtual; abstract;
  end;

  TOne = class(TSource)
  public
    function Next: Integer; override;
  end;

function TAnimal.Legs: Integer;
begin
  Result := FLegs;
end;

function TAnimal.Name: string;
begin
  Result := 'animal';
end;

function TAnimal.Sound: string;
begin
  Result := '...';
end;

function TBird.Name: string;
begin
  Result := 'bird';
end;

function TUnused.Sound: string;
begin
  Result := 'unused';
end;

function TOne.Next: Integer;
begin
  Result := 1;
end;

procedure Show(A: TAnimal; B: TBird; S: TSource);
begin
  WriteLn(A.Legs);
  WriteLn(A.Name);
  WriteLn(B.Name);
  WriteLn(A.Sound);
  WriteLn(S.Next);
end;

begin
  var A := TAnimal.Create;
  var B := TBird.Create;
  var S := TOne.Create;
  Show(A, B, S);
  Show(B, B, S);
  S.Free;
  B.Free;
  A.Free;
end.
