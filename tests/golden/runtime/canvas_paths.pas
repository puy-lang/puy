program CanvasPaths;

// The commands TPath2D makes of its methods (docs/spec/stdlib/Puy.Canvas/README.md 3).

uses
  Puy.Canvas, Puy.Canvas.Recording, System.Math, System.SysUtils;

procedure Show(const Name: string; const Path: TPath2D);
begin
  var Recording := TRecordingBackend.Create;
  Recording.Clip(Path, TFillRule.NonZero);
  Write(Name, ': ', Recording.ToText.Substring(5));
end;

procedure Build(const Name: string; const Body: TProc<TPath2D>);
begin
  var Path := TPath2D.Create;
  Body(Path);
  Show(Name, Path);
end;

begin
  Build('starts with a line', procedure(P: TPath2D) begin P.LineTo(1, 2); P.LineTo(3, 4); end);
  Build('starts with quad', procedure(P: TPath2D) begin P.QuadTo(1, 2, 3, 4); end);
  Build('starts with curve', procedure(P: TPath2D) begin P.CurveTo(1, 2, 3, 4, 5, 6); end);
  // Lines without a length
  Build('same point', procedure(P: TPath2D) begin P.MoveTo(1, 2); P.LineTo(1, 2); end);
  Build('back to the start', procedure(P: TPath2D)
  begin
    P.MoveTo(1, 2);
    P.LineTo(3, 4);
    P.Close;
    P.LineTo(1, 2);
    P.LineTo(5, 6);
  end);
  // Nothing to close
  Build('close alone', procedure(P: TPath2D) begin P.Close; end);
  Build('close a point', procedure(P: TPath2D) begin P.MoveTo(1, 2); P.Close; end);
  Build('close twice', procedure(P: TPath2D) begin P.LineTo(1, 2); P.LineTo(3, 4); P.Close; P.Close; end);

  Build('rect', procedure(P: TPath2D) begin P.Rect(1, 2, 10, 20); end);
  Build('rect negative', procedure(P: TPath2D) begin P.Rect(1, 2, -10, 20); end);
  Build('rect flat', procedure(P: TPath2D) begin P.Rect(1, 2, 10, 0); end);
  Build('rect point', procedure(P: TPath2D) begin P.Rect(1, 2, 0, 0); end);
  Build('round rect', procedure(P: TPath2D) begin P.RoundRect(0, 0, 30, 20, 5); end);
  // The radius is at most half of the shorter side
  Build('round rect full', procedure(P: TPath2D) begin P.RoundRect(0, 0, 30, 20, 99); end);
  Build('round rect negative', procedure(P: TPath2D) begin P.RoundRect(30, 0, -30, 20, 5); end);
  Build('round rect 0', procedure(P: TPath2D) begin P.RoundRect(0, 0, 30, 20, 0); end);

  Build('arc quarter', procedure(P: TPath2D) begin P.Arc(0, 0, 10, 0, Pi / 2); end);
  Build('arc half', procedure(P: TPath2D) begin P.Arc(0, 0, 10, 0, Pi); end);
  // The end is in the other direction: the long way
  Build('arc long way', procedure(P: TPath2D) begin P.Arc(0, 0, 10, 0, -Pi / 2); end);
  Build('arc counter', procedure(P: TPath2D) begin P.Arc(0, 0, 10, 0, -Pi / 2, True); end);
  Build('arc counter long', procedure(P: TPath2D) begin P.Arc(0, 0, 10, 0, 3.5 * Pi, True); end);
  Build('arc circle', procedure(P: TPath2D) begin P.Arc(0, 0, 10, 0, 2 * Pi); end);
  Build('arc 3 turns', procedure(P: TPath2D) begin P.Arc(0, 0, 10, 0, 6 * Pi); end);
  Build('arc turn back', procedure(P: TPath2D) begin P.Arc(0, 0, 10, 0, -2 * Pi); end);
  Build('arc none', procedure(P: TPath2D) begin P.Arc(0, 0, 10, 0, 0); end);
  Build('arc radius 0', procedure(P: TPath2D) begin P.Arc(1, 2, 0, 0, 1); end);
  Build('arc after a line', procedure(P: TPath2D)
  begin
    P.MoveTo(0, 0);
    P.Arc(20, 0, 10, 0, Pi / 2);
  end);
  // Such an angle has no meaning, but does not fail
  Build('arc huge', procedure(P: TPath2D)
  begin
    P.Arc(0, 0, 0, -1E300, 1E300);
    P.Arc(0, 0, 0, 1E300, -1E300);
  end);
  // Points that are not numbers stay in the path, for the backend to refuse
  Build('not a number', procedure(P: TPath2D)
  begin
    P.LineTo(NaN, 1);
    P.Arc(0, 0, 1, 0, Infinity);
    P.RoundRect(0, 0, 1, 1, NaN);
  end);

  // Append goes on where the other path ended
  var A := TPath2D.Create;
  A.MoveTo(0, 0);
  A.LineTo(1, 1);
  var B := TPath2D.Create;
  B.Append(A);
  B.Append(TPath2D.Create);
  B.LineTo(1, 1);
  B.LineTo(2, 2);
  B.Append(B);
  Show('append', B);
  Show('appended', A);

  // A clone, and the arrays of a path, do not change with the path
  var Copied := A.Clone;
  var Ops := A.Ops;
  var Points := A.Points;
  A.LineTo(9, 9);
  Copied.LineTo(5, 5);
  Show('path', A);
  Show('clone', Copied);
  A.Clear;
  WriteLn('empty: ', A.IsEmpty, ' ', Copied.IsEmpty);
  A.MoveTo(7, 7);
  Show('cleared', A);
  Write('arrays:');
  for var Op in Ops do
    Write(' ', Op);
  for var N in Points do
    Write(' ', N:0:0);
  WriteLn;
end.
