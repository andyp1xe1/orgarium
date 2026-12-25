;; Print the text of the source, example and export blocks Org reads in each document.
;; Usage: emacs -Q --batch -l blocks.el IN OUT ORG-LISP-DIR ORG-VERSION, documents separated by NUL bytes.
(let* ((args command-line-args-left)
       (in (pop args))
       (out (pop args))
       (lisp (pop args))
       (pin (pop args))
       (coding-system-for-read 'utf-8-unix)
       (coding-system-for-write 'utf-8-unix))
  (setq command-line-args-left nil)
  (add-to-list 'load-path lisp)
  (require 'org)
  (unless (equal (org-version) pin)
    (error "Org %s loaded from %s; the tests pin Org %s" (org-version) lisp pin))
  (require 'org-element)
  (setq org-element-use-cache nil)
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
                      '(src-block example-block export-block)
                    (lambda (b) (org-element-property :value b))))))))))
