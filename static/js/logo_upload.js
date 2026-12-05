(function () {
  function initLogoPicker(root) {
    var fileInput = root.querySelector("[data-logo-file-input]");
    var hiddenInput = root.querySelector("[data-logo-upload-data]");
    var urlInput = root.querySelector("[data-logo-url-input]");
    var previewImgs = root.querySelectorAll("[data-logo-preview]");
    var fileLabel = root.querySelector("[data-logo-filename]");
    var basePath = root.getAttribute("data-base-path") || "";
    var fallbackLogo = root.getAttribute("data-fallback-logo") || "";
    if (!fileInput || !hiddenInput) return;

    function resolveLogoUrl(rawUrl) {
      var url = rawUrl.trim();
      if (!basePath || !url.startsWith("/") || url.startsWith("//")) return url;
      if (url === basePath || url.startsWith(basePath + "/")) return url;
      return basePath + url;
    }

    function applyDataUrl(dataUrl, name) {
      hiddenInput.value = dataUrl;
      previewImgs.forEach(function (img) {
        img.src = dataUrl;
        img.hidden = false;
      });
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
        var img = new Image();
        img.onload = function () {
          // Keep small images lossless; normalize larger files to a compact PNG.
          if (file.size <= 240 * 1024) {
            applyDataUrl(raw, file.name);
            return;
          }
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
        img.onerror = function () {
          hiddenInput.value = "";
          fileInput.value = "";
          if (fileLabel) fileLabel.textContent = "";
          previewImgs.forEach(function (preview) {
            preview.src = fallbackLogo;
            preview.hidden = false;
          });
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
        if (previewImgs.length) {
          var url = urlInput.value.trim();
          previewImgs.forEach(function (img) {
            img.src = url ? resolveLogoUrl(url) : fallbackLogo;
            img.hidden = false;
          });
        }
      });
    }
  }

  document.querySelectorAll("[data-logo-picker]").forEach(initLogoPicker);
})();
