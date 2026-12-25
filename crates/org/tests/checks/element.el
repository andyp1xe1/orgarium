;; Print what org-element reads in each document: elements, inline objects with where they start and end, and plain text with U+200B.
;; Usage: emacs -Q --batch -l element.el IN OUT ORG-LISP-DIR ORG-VERSION, documents separated by NUL bytes.
(let* ((args command-line-args-left)
       (in (pop args))
       (out (pop args))
       (lisp (pop args))
       (pin (pop args))
       (objects '(bold italic underline strike-through code verbatim link
                  timestamp latex-fragment footnote-reference statistics-cookie
                  entity export-snippet macro inline-babel-call inline-src-block))
       (elements '(headline planning property-drawer drawer item table src-block
                   example-block quote-block center-block special-block verse-block
                   export-block comment-block latex-environment fixed-width
                   horizontal-rule footnote-definition clock comment dynamic-block
                   diary-sexp))
       ;; We read a drawer or a dynamic block as one block, and no objects in
       ;; verse blocks, keywords or node properties.
       (opaque '(dynamic-block drawer))
       (no-objects '(keyword dynamic-block drawer verse-block node-property))
       (coding-system-for-read 'utf-8-unix)
       (coding-system-for-write 'utf-8-unix))
  (setq command-line-args-left nil)
  (add-to-list 'load-path lisp)
  (require 'org)
  (unless (equal (org-version) pin)
    (error "Org %s loaded from %s; the tests pin Org %s" (org-version) lisp pin))
  (require 'org-element)
  (setq org-element-use-cache nil)
  ;; Org fails on a TODO word with no name, as in `#+TODO: A ()'.
  (advice-add 'org-assign-fast-keys :override #'identity)
  (defun element-show (s)
    (replace-regexp-in-string
     "​" "<ZWSP>"
     (string-trim (replace-regexp-in-string "[ \t\n]+" " " s))))
  (defun element-line (o)
    (let ((type (org-element-type o)))
      (cond
       ((stringp o)
        (when (and (string-search "​" o)
                   (org-element-lineage o '(paragraph))
                   (not (org-element-lineage o no-objects)))
          (format "TEXT\t%s\n" (element-show o))))
       ((eq type 'headline)
        (let ((p (org-element-property :priority o)))
          (format "headline\t%s\t%s\t%s\t%s\n"
                  (or (org-element-property :todo-keyword o) "-")
                  (cond ((null p) "-") ((<= p 64) (number-to-string p)) (t (char-to-string p)))
                  (org-element-property :raw-value o)
                  (mapconcat #'identity (org-element-property :tags o) ":"))))
        ((memq type elements)
         (unless (org-element-lineage o opaque)
           (format "%s\n" type)))
        ;; Radio links are implicit references that Orgarium does not support yet.
        ((and (eq type 'link) (equal (org-element-property :type o) "radio")) nil)
        ((not (org-element-lineage o no-objects))
        (let ((begin (org-element-property :begin o))
              (end (- (org-element-property :end o)
                      (or (org-element-property :post-blank o) 0))))
          (format "%s\t%d\t%d\t%s\n" type begin end
                  (element-show (buffer-substring-no-properties begin end))))))))
  (let ((docs (with-temp-buffer
                (insert-file-contents in)
                (split-string (buffer-string) "\0"))))
    (with-temp-file out
      (insert (org-version))
      (dolist (doc docs)
        (insert "\0")
        (insert
         (with-temp-buffer
           (insert doc)
           (org-mode)
           (apply #'concat
                  (org-element-map (org-element-parse-buffer)
                      (append '(plain-text) elements objects)
                    #'element-line))))))))
