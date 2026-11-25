-- examples/mysql schema for the stored-proc demo.
-- Defaults assume database `test` (typical local MySQL). Change USE / the
-- mysql CLI database argument to match your own credentials in Application.cfc.
--
--   mysql -h 127.0.0.1 -u root test < examples/mysql/schema.sql

USE `test`;

DROP PROCEDURE IF EXISTS `sp_echo_out`;
DROP PROCEDURE IF EXISTS `sp_bump_inout`;
DROP PROCEDURE IF EXISTS `sp_list_products`;
DROP PROCEDURE IF EXISTS `sp_product_report`;
DROP TABLE IF EXISTS `sp_order_lines`;
DROP TABLE IF EXISTS `sp_products`;

CREATE TABLE `sp_products` (
  `id` INT UNSIGNED NOT NULL AUTO_INCREMENT,
  `sku` VARCHAR(32) NOT NULL,
  `name` VARCHAR(100) NOT NULL,
  `price` DECIMAL(10,2) NOT NULL DEFAULT 0,
  `active` TINYINT(1) NOT NULL DEFAULT 1,
  PRIMARY KEY (`id`),
  UNIQUE KEY `uk_sku` (`sku`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE `sp_order_lines` (
  `id` INT UNSIGNED NOT NULL AUTO_INCREMENT,
  `product_id` INT UNSIGNED NOT NULL,
  `qty` INT NOT NULL,
  PRIMARY KEY (`id`),
  KEY `idx_product` (`product_id`),
  CONSTRAINT `fk_sp_ol_product` FOREIGN KEY (`product_id`) REFERENCES `sp_products` (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

INSERT INTO `sp_products` (`sku`, `name`, `price`, `active`) VALUES
  ('SKU-MUG', 'Ceramic Mug', 8.25, 1),
  ('SKU-COF', 'Coffee Beans', 12.00, 1),
  ('SKU-TEA', 'Green Tea', 4.50, 1);

INSERT INTO `sp_order_lines` (`product_id`, `qty`)
SELECT `id`, 2 FROM `sp_products` WHERE `sku` = 'SKU-TEA'
UNION ALL
SELECT `id`, 1 FROM `sp_products` WHERE `sku` = 'SKU-MUG';

DELIMITER $$

CREATE PROCEDURE `sp_echo_out`(
  IN p_sku VARCHAR(32),
  OUT p_name VARCHAR(100),
  OUT p_price DECIMAL(10,2)
)
BEGIN
  SELECT `name`, `price` INTO p_name, p_price
  FROM `sp_products`
  WHERE `sku` = p_sku
  LIMIT 1;
END$$

CREATE PROCEDURE `sp_bump_inout`(
  INOUT p_n INT
)
BEGIN
  SET p_n = IFNULL(p_n, 0) + 1;
END$$

CREATE PROCEDURE `sp_list_products`(
  IN p_active TINYINT
)
BEGIN
  SELECT `sku`, `name`, `price`
  FROM `sp_products`
  WHERE `active` = p_active
  ORDER BY `sku`;
END$$

CREATE PROCEDURE `sp_product_report`()
BEGIN
  SELECT `sku`, `name` FROM `sp_products` ORDER BY `sku`;
  SELECT p.`sku`, SUM(ol.`qty`) AS `units`
  FROM `sp_order_lines` ol
  INNER JOIN `sp_products` p ON p.`id` = ol.`product_id`
  GROUP BY p.`sku`
  ORDER BY p.`sku`;
END$$

DELIMITER ;
