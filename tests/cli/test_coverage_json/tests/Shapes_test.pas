unit Shapes_test;

interface

implementation

uses
  Shapes, Puy.Tasks, Puy.Isolates;

[Test]
procedure Works;
begin
  var P := TPoint.Create;
  P.X := 1;
  P.Y := 2;
  Assert(not Same(P, TPoint.Create));
  Assert(Apply(3) = 12);
  Assert(TPair<Integer, string>.Create.Show = 'pair');
  TIsolate.Run(InIsolate).Wait;
end;

[Test, Skip('later')]
procedure Later;
begin
end;

end.
