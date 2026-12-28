type
  // The data of an image is broken, or of a kind that is not supported
  EImageError = class(Exception);
  // The image is larger than the limits of the call, or than its format can hold
  EImageTooLargeError = class(EImageError);

  // A color in sRGB, not multiplied by its opacity A
  TRgbaColor = record
    R, G, B, A: Byte;
    constructor Create(R, G, B: Byte; A: Byte = 255);
    // $RRGGBBAA: $FF0000FF is opaque red
    class operator Implicit(Value: Cardinal): TRgbaColor;
  end;

  // The largest image a call reads. 0 stands for the default, so Default(TImageLimits) can be
  // used as it is
  TImageLimits = record
    // The width and the height each; the default is 32768
    MaxSide: Integer;
    // The width times the height; the default is 50000000
    MaxPixels: Int64;
  end;
