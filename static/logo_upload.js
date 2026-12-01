(function () {
  function initLogoPicker(root) {
    var fileInput = root.querySelector("[data-logo-file-input]");
    var hiddenInput = root.querySelector("[data-logo-upload-data]");
    var urlInput = root.querySelector("[data-logo-url-input]");
    var previewImg = root.querySelector("[data-logo-preview]");
    var fileLabel = root.querySelector("[data-logo-filename]");
    if (!fileInput || !hiddenInput) return;

    function applyDataUrl(dataUrl, name) {
      hiddenInput.value = dataUrl;
      if (previewImg) {
        previewImg.src = dataUrl;
        previewImg.hidden = false;
      }
      if (fileLabel) fileLabel.textContent = name || "";
      if (urlInput) urlInput.value = "";
    }

    fileInput.addEventListener("change", function () {
      var file = fileInput.files && fileInput.files[0];
      if (!file) return;
      if (!/^image\/(png|jpeg|webp)$/.test(file.type)) {
        fileInput.value = "";
        return;
      }
      var reader = new FileReader();
      reader.onload = function (ev) {
        var raw = ev.target && ev.target.result;
        if (typeof raw !== "string") return;
        // If file is already small (<240 KB), keep original lossless bytes
        if (file.size <= 240 * 1024) {
          applyDataUrl(raw, file.name);
          return;
        }
        // Otherwise downscale cleanly to max 256x256 PNG so it fits comfortably
        var img = new Image();
        img.onload = function () {
          var maxDim = 256;
          var scale = Math.min(1, maxDim / Math.max(img.width || 1, img.height || 1));
          var w = Math.max(1, Math.round(img.width * scale));
          var h = Math.max(1, Math.round(img.height * scale));
          var canvas = document.createElement("canvas");
          canvas.width = w;
          canvas.height = h;
          var ctx = canvas.getContext("2d");
          if (ctx) {
            ctx.drawImage(img, 0, 0, w, h);
            applyDataUrl(canvas.toDataURL("image/png"), file.name);
          }
        };
        img.src = raw;
      };
      reader.readAsDataURL(file);
    });

    if (urlInput) {
      urlInput.addEventListener("input", function () {
        hiddenInput.value = "";
        if (fileInput) fileInput.value = "";
        if (fileLabel) fileLabel.textContent = "";
      });
    }
  }

  document.querySelectorAll("[data-logo-picker]").forEach(initLogoPicker);
})();
