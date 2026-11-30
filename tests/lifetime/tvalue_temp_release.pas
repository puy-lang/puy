program TValueTempRelease;

// When an instance of a reference counted class wrapped in a TValue is destroyed (rtti.md 3.8,
// design/lifetime.md 3.3, 3.4): a TValue variable lets go of it when emptied; a TValue or an
// `array of TValue` made in an argument is a temporary and holds it until the end of the routine
// (in the main program, until the end of its body, before the global variables are let go of),
// not until the isolate ends; so does the counted copy of a global variable read into a TValue.

uses System.Rtti;

type
  TNode = class(TRefObject)
  public
    Name: string;
    constructor Create(const AName: string);
    destructor Destroy; override;
  end;

var
  G: TNode;
  Kept: TNode;

constructor TNode.Create(const AName: string);
begin
  Name := AName;
end;

destructor TNode.Destroy;
begin
  WriteLn('destroy ', Name);
  inherited;
end;

procedure Show(const Args: array of TValue);
begin
  WriteLn('show ', Length(Args));
end;

procedure ShowOne(const V: TValue);
begin
  WriteLn('show one ', V.AsType<TNode>.Name);
end;

procedure Variable;
var
  N: TNode;
  V: TValue;
begin
  N := TNode.Create('variable');
  V := N;
  if not V.IsEmpty then
    WriteLn('holds');
  V := TValue.Empty;
  N := nil;
  WriteLn('variable emptied');
  if V.IsEmpty then
    WriteLn('variable end');
end;

procedure OpenArray;
var
  N: TNode;
begin
  N := TNode.Create('open array');
  Show([N]);
  N := nil;
  WriteLn('open array end');
end;

procedure FromConst;
var
  N: TNode;
begin
  N := TNode.Create('from');
  ShowOne(TValue.From<TNode>(N));
  N := nil;
  WriteLn('from end');
end;

procedure GlobalCopy;
var
  V: TValue;
begin
  G := TNode.Create('global');
  V := G;
  if not V.IsEmpty then
    WriteLn('holds');
  V := TValue.Empty;
  G := nil;
  WriteLn('global emptied');
  if V.IsEmpty then
    WriteLn('global end');
end;

begin
  // Let go of with the global variables, after the main program's temporaries
  Kept := TNode.Create('kept global');
  Variable;
  WriteLn('after variable');
  OpenArray;
  WriteLn('after open array');
  FromConst;
  WriteLn('after from');
  GlobalCopy;
  WriteLn('after global');
  G := TNode.Create('main');
  Show([G]);
  G := nil;
  WriteLn('main end');
end.
