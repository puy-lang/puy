type
  // How to write a JPEG; Default(TJpegOptions) is what the calls without options use
  TJpegOptions = record
    // 1 to 100; 0 stands for the default, 85
    Quality: Integer;
    // True keeps the colors at the full size (4:4:4); False halves them both ways (4:2:0)
    FullColors: Boolean;
    // What shows through the transparent pixels, white if there is no value. Its A is not used
    Background: Nullable<TRgbaColor>;
  end;
