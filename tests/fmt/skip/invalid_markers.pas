program InvalidMarkers;
// Markers that do not take effect are plain comments (W0042)
begin
  // puy-fmt: on
  A  ;
  X := 1 +
    // puy-fmt: off
    2;
  B  ; // puy-fmt: off
  //puy-fmt: off
  // puy-fmt: off  
  C  ;
  if A then
  begin
    // puy-fmt: on
    D  ;
  end;
  // puy-fmt: on
  E  ;
end.
